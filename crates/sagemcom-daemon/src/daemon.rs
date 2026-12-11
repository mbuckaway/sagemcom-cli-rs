// SPDX-License-Identifier: MIT

//! Run the daemon startup and the monitor loop.
//!
//! [`run`] loads the strict configuration, loads the password, builds the API
//! client, binds the control socket, starts the control server and runs one
//! cycle per interval through the shared runtime in [`crate::state`]. The loop
//! re-logs in after an auth or session error and logs out inside the shutdown
//! deadline (`DESIGN.md` §10.6-§10.7). A bind failure exits 2 before the loop
//! starts.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sagemcom_api::{
    ApiError, ApiMode, Client, ClientConfig, EncryptionMethod, RandNonceSource, ReqwestTransport,
};
use secrecy::{ExposeSecret, SecretString};
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};

use crate::cli::{Cli, ExitStatus, RunContext};
use crate::client::{LoginFailure, ModemClient, classify_login_error};
use crate::config::{self, DaemonConfig};
use crate::control;
use crate::logging;
use crate::probes::{Probes, RealProbes};
use crate::state::{CycleOrigin, Shared};

/// Set the cap on the logout request at shutdown (`DESIGN.md` §10.7).
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(2);
/// Set the internal deadline for the whole shutdown (`DESIGN.md` §10.7).
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(8);
/// Set the interval below which startup logs a warning (`DESIGN.md` §10.3).
const SHORT_INTERVAL_FLOOR: Duration = Duration::from_secs(30);
/// Set the consecutive re-login failures that end the daemon.
const MAX_LOGIN_FAILURES: u32 = 3;
/// Set the smallest interval that the loop accepts.
const MIN_INTERVAL_SECS: u64 = 1;
/// Set the largest interval that the loop waits, matching the schema bound.
const MAX_INTERVAL_SECS: u64 = 86_400;
/// Hold the clamped fallback interval of [`next_deadline`].
const MAX_INTERVAL: Duration = Duration::from_secs(MAX_INTERVAL_SECS);

/// Hold the loaded startup inputs.
struct Prepared {
    /// Hold the validated configuration.
    config: DaemonConfig,
    /// Hold the password until the client settings copy it.
    password: SecretString,
    /// Hold the resolved configuration path that the control plane persists.
    path: PathBuf,
}

/// Report whether startup may continue or must stop.
enum PreparedOutcome {
    /// Report that the daemon may log in.
    Ready(Box<Prepared>),
    /// Report that startup stops with this status.
    Exit(ExitStatus),
}

/// Run the monitor loop around one shared runtime.
///
/// The test suite builds the shared runtime from recording fakes; [`run`]
/// builds it from the HTTP transport and the host probes. The daemon binds no
/// socket in this module; the control plane owns the bind (`DESIGN.md` §11.1).
#[derive(Debug)]
pub struct Daemon {
    /// Hold the state that the loop and a control request share.
    shared: Arc<Shared>,
}

impl Daemon {
    /// Build a daemon from a client, a probe set, a validated configuration
    /// and a shutdown channel.
    ///
    /// This constructor leaves the configuration path empty, because a unit
    /// test never persists a configuration. [`Daemon::with_config_path`] is the
    /// production constructor.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "a constructor takes the four independent startup inputs"
    )]
    pub fn new<C: ModemClient + 'static, P: Probes + Sync + 'static>(
        client: C,
        probes: P,
        config: DaemonConfig,
        shutdown: watch::Sender<bool>,
    ) -> Self {
        Self::with_config_path(client, probes, config, PathBuf::new(), shutdown)
    }

    /// Build a daemon that keeps the resolved configuration path.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "the production constructor adds the resolved configuration path"
    )]
    pub fn with_config_path<C: ModemClient + 'static, P: Probes + Sync + 'static>(
        client: C,
        probes: P,
        config: DaemonConfig,
        config_path: PathBuf,
        shutdown: watch::Sender<bool>,
    ) -> Self {
        Self {
            shared: Arc::new(Shared::new(
                Box::new(client),
                Box::new(probes),
                config,
                config_path,
                shutdown,
            )),
        }
    }

    /// Return the shared runtime that the control plane reads.
    #[must_use]
    pub fn shared(&self) -> Arc<Shared> {
        Arc::clone(&self.shared)
    }

    /// Log in once, run the loop until shutdown, then log out.
    ///
    /// Return [`ExitStatus::Authentication`] after three consecutive re-login
    /// failures, [`ExitStatus::Network`] when the startup login cannot reach a
    /// usable modem, and [`ExitStatus::Success`] after a clean shutdown. A
    /// shutdown request during the startup login returns success without a
    /// logout, because no session exists yet (`DESIGN.md` §3.4).
    #[must_use]
    pub async fn run(self) -> ExitStatus {
        let shared = self.shared;
        let mut shutdown = shared.shutdown().subscribe();
        let attempt = tokio::select! {
            biased;
            () = shutdown_request(&mut shutdown) => {
                log_shutdown(&shared, "shutdown");
                return ExitStatus::Success;
            }
            result = login(&shared) => result,
        };
        if let Err(error) = attempt {
            let failure = classify_login_error(&error);
            tracing::warn!(?failure, %error, "the startup login failed");
            log_shutdown(&shared, "startup_login_failed");
            return startup_status(failure);
        }
        let interval = interval_from(&shared.config());
        if interval < SHORT_INTERVAL_FLOOR {
            tracing::warn!(
                interval_secs = interval.as_secs(),
                floor_secs = SHORT_INTERVAL_FLOOR.as_secs(),
                "the cycle interval is shorter than one cycle may take"
            );
        }
        let status = run_loop(&shared, &mut shutdown).await;
        shutdown_client(&shared, &mut shutdown).await;
        log_shutdown(&shared, shutdown_reason(status));
        status
    }
}

/// Load and validate the configuration, then load the password.
fn prepare(cli: &Cli, context: &mut RunContext<'_>) -> io::Result<PreparedOutcome> {
    let Some(path) = config::resolve_config_path(cli.config.as_deref(), context.env) else {
        writeln!(
            context.stderr,
            "error: cannot resolve the config path: set --config or HOME"
        )?;
        return Ok(PreparedOutcome::Exit(ExitStatus::Usage));
    };
    let loaded = match config::load_config(&path) {
        Ok(loaded) => loaded,
        Err(error) => {
            writeln!(context.stderr, "error: {error}")?;
            return Ok(PreparedOutcome::Exit(ExitStatus::Usage));
        }
    };
    if loaded.used_defaults {
        writeln!(
            context.stderr,
            "warning: {} not found; using the built-in defaults",
            path.display()
        )?;
    }
    if let Err(error) = loaded.config.validate() {
        writeln!(context.stderr, "error: {error}")?;
        return Ok(PreparedOutcome::Exit(ExitStatus::Usage));
    }
    match config::load_secret(context.env, cli.env_file.as_deref()) {
        Ok(password) => Ok(PreparedOutcome::Ready(Box::new(Prepared {
            config: loaded.config,
            password,
            path,
        }))),
        Err(error) => {
            writeln!(context.stderr, "error: {error}")?;
            Ok(PreparedOutcome::Exit(ExitStatus::Authentication))
        }
    }
}

/// Build the API client settings from the daemon configuration and password.
fn client_config(config: &DaemonConfig, password: &str) -> ClientConfig {
    ClientConfig {
        host: format!("{}:{}", config.modem.host, config.modem.port),
        user: config.modem.user.clone(),
        password: password.to_owned(),
        saltrouter_compat: false,
        authentication_method: EncryptionMethod::Sha512,
        api_mode: ApiMode::Auto,
    }
}

/// Return the log path that startup reports.
///
/// The process sink resolves the same path from the flag, the environment and
/// the platform default, so the startup summary names the file that is really
/// written, not only an explicit `--log-file`.
fn resolve_log_file(cli: &Cli, env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    logging::resolve_log_path(cli.log_file.as_deref(), env, config::current_platform())
}

/// Log the startup fields that are safe to share.
#[expect(
    clippy::too_many_arguments,
    reason = "the startup summary reports the client, the limits, the interval and the log file"
)]
fn log_startup(
    settings: &ClientConfig,
    config: &DaemonConfig,
    interval: Duration,
    log_file: Option<&Path>,
) {
    let log_file = log_file.map_or_else(|| "none".to_owned(), |path| path.display().to_string());
    let socket_path = config.control.socket_path.display().to_string();
    tracing::info!(
        host = %settings.host,
        user = %settings.user,
        interval_secs = interval.as_secs(),
        failure_threshold = config.daemon.failure_threshold,
        reboot_cooldown_secs = config.daemon.reboot_cooldown_secs,
        max_reboots_per_run = config.daemon.max_reboots_per_run,
        scheduled_reboot_secs = config.daemon.scheduled_reboot_secs,
        scheduled_reboot_weekday = %config.daemon.scheduled_reboot_weekday,
        scheduled_reboot_time = %config.daemon.scheduled_reboot_time,
        log_file = %log_file,
        socket_path = %socket_path,
        "starting the daemon"
    );
}

/// Return the documented shutdown reason of one exit status.
const fn shutdown_reason(status: ExitStatus) -> &'static str {
    match status {
        ExitStatus::Success => "shutdown",
        ExitStatus::Failure => "failure",
        ExitStatus::Usage => "usage",
        ExitStatus::Authentication => "relogin_limit",
        ExitStatus::Network => "network",
    }
}

/// Log the one shutdown line with its reason and the current uptime.
fn log_shutdown(shared: &Shared, reason: &str) {
    tracing::info!(
        reason = %reason,
        uptime_secs = shared.status_snapshot().uptime_secs,
        "stopping the daemon"
    );
}

/// Return the cycle interval, kept positive for a directly built daemon.
fn interval_from(config: &DaemonConfig) -> Duration {
    let secs = u64::try_from(config.daemon.interval_secs).unwrap_or(MIN_INTERVAL_SECS);
    Duration::from_secs(secs.max(MIN_INTERVAL_SECS))
}

/// Return the deadline that follows one loop iteration.
///
/// `interval_from` accepts any `i64`, so a directly built daemon may hold a
/// value that `Instant + Duration` cannot represent. `checked_add` keeps the
/// arithmetic total and falls back to the schema's maximum wait.
fn next_deadline(shared: &Shared) -> Instant {
    let now = Instant::now();
    now.checked_add(interval_from(&shared.config()))
        .or_else(|| now.checked_add(MAX_INTERVAL))
        .unwrap_or(now)
}

/// Map one startup login failure to its exit status.
fn startup_status(failure: LoginFailure) -> ExitStatus {
    match failure {
        LoginFailure::Auth => ExitStatus::Authentication,
        LoginFailure::Network | LoginFailure::Unreachable => ExitStatus::Network,
    }
}

/// Log in through the shared client.
async fn login(shared: &Shared) -> Result<(), ApiError> {
    let mut client = shared.client().lock().await;
    client.login().await
}

/// Log out through the shared client.
async fn logout(shared: &Shared) -> Result<(), ApiError> {
    let mut client = shared.client().lock().await;
    client.logout().await
}

/// Run the loop until shutdown or a re-login failure limit.
///
/// The first cycle runs at once. After each cycle the loop waits the current
/// configured interval, so an interval change applies from the next wait. The
/// loop `try_lock`s the shared cycle lock: a tick that arrives while a control
/// check holds it is skipped, never queued, so two cycles cannot overlap
/// (`DESIGN.md` §3.4, §10.2).
async fn run_loop(shared: &Shared, shutdown: &mut watch::Receiver<bool>) -> ExitStatus {
    let mut login_failures = 0_u32;
    let mut deadline = Instant::now();
    loop {
        tokio::select! {
            biased;
            () = shutdown_request(shutdown) => return ExitStatus::Success,
            () = sleep_until(deadline) => {}
        }
        let Ok(guard) = shared.cycle_lock().try_lock() else {
            tracing::debug!("a control check holds the cycle lock; the tick is skipped");
            deadline = next_deadline(shared);
            continue;
        };
        let run = tokio::select! {
            biased;
            () = shutdown_request(shutdown) => return ExitStatus::Success,
            run = shared.run_cycle(CycleOrigin::Scheduled) => run,
        };
        drop(guard);
        deadline = next_deadline(shared);
        if !run.relogin {
            continue;
        }
        let limit = tokio::select! {
            biased;
            () = shutdown_request(shutdown) => return ExitStatus::Success,
            limit = relogin(shared, &mut login_failures) => limit,
        };
        if limit {
            return ExitStatus::Authentication;
        }
        deadline = next_deadline(shared);
    }
}

/// Run one re-login and report whether the failure limit is reached.
async fn relogin(shared: &Shared, failures: &mut u32) -> bool {
    match login(shared).await {
        Ok(()) => {
            *failures = 0;
            tracing::info!("the re-login succeeded");
            false
        }
        Err(error) => {
            *failures = failures.saturating_add(1);
            tracing::warn!(failures = *failures, %error, "the re-login failed");
            *failures >= MAX_LOGIN_FAILURES
        }
    }
}

/// Wait until the daemon receives a shutdown request.
///
/// A fresh subscription misses a `true` that was set before it subscribed, so
/// the value is checked first, mirroring `control::wait_for_shutdown`. A
/// receiver whose sender is already gone reports the error on every poll, so
/// waiting would spin; pend instead, because no further request can arrive.
async fn shutdown_request(shutdown: &mut watch::Receiver<bool>) {
    loop {
        if *shutdown.borrow_and_update() {
            return;
        }
        if shutdown.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Log out inside the shutdown deadline.
async fn shutdown_client(shared: &Shared, shutdown: &mut watch::Receiver<bool>) {
    let sequence = shutdown_sequence(shared, shutdown);
    if tokio::time::timeout(SHUTDOWN_DEADLINE, sequence)
        .await
        .is_err()
    {
        tracing::warn!(
            deadline_secs = SHUTDOWN_DEADLINE.as_secs(),
            "the shutdown deadline was reached"
        );
    }
}

/// Log out, unless a second shutdown request skips the wait.
async fn shutdown_sequence(shared: &Shared, shutdown: &mut watch::Receiver<bool>) {
    let attempt = async {
        match tokio::time::timeout(LOGOUT_TIMEOUT, logout(shared)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!(%error, "the logout failed"),
            Err(_) => tracing::warn!("the logout timed out"),
        }
    };
    tokio::pin!(attempt);
    tokio::select! {
        biased;
        _ = shutdown.changed() => {
            tracing::info!("a second shutdown request skips the logout wait");
        }
        () = &mut attempt => {}
    }
}

/// Forward SIGTERM and SIGINT into the shutdown channel.
#[cfg(unix)]
fn install_shutdown_signals(shutdown: &watch::Sender<bool>) {
    use tokio::signal::unix::{SignalKind, signal};

    let (Ok(mut terminate), Ok(mut interrupt)) = (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
    ) else {
        return;
    };
    let shutdown = shutdown.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = interrupt.recv() => {}
            }
            if shutdown.send(true).is_err() {
                break;
            }
        }
    });
}

/// Use the shutdown channel only on a platform without Unix signals.
#[cfg(not(unix))]
fn install_shutdown_signals(_shutdown: &watch::Sender<bool>) {}

/// Return whether the process runs in an agent context without the override.
///
/// The daemon may reboot the modem, which no agent may trigger, so `AGENT=1`
/// alone refuses startup. `SAGEMCOM_ALLOW_AGENT=1` is the deliberate operator
/// override (`DESIGN.md` §15.4).
fn refuses_agent_context(env: &dyn Fn(&str) -> Option<String>) -> bool {
    env("AGENT").as_deref() == Some("1") && env("SAGEMCOM_ALLOW_AGENT").as_deref() != Some("1")
}

/// Load the startup inputs, build the modem client, bind the control socket
/// and run the monitor loop.
///
/// # Errors
///
/// Return the error of a write to standard error.
pub async fn run(cli: &Cli, context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    if refuses_agent_context(context.env) {
        writeln!(
            context.stderr,
            "error: refusing to run with AGENT=1: the daemon can reboot the modem; \
             set SAGEMCOM_ALLOW_AGENT=1 to override"
        )?;
        return Ok(ExitStatus::Failure);
    }
    let prepared = match prepare(cli, context)? {
        PreparedOutcome::Ready(prepared) => *prepared,
        PreparedOutcome::Exit(status) => return Ok(status),
    };
    let transport = match ReqwestTransport::new() {
        Ok(transport) => transport,
        Err(error) => {
            writeln!(
                context.stderr,
                "error: cannot reach a usable modem: {error}"
            )?;
            return Ok(ExitStatus::Network);
        }
    };
    let settings = client_config(&prepared.config, prepared.password.expose_secret());
    log_startup(
        &settings,
        &prepared.config,
        interval_from(&prepared.config),
        resolve_log_file(cli, context.env).as_deref(),
    );
    let socket_path = prepared.config.control.socket_path.clone();
    let client = Client::new(transport, settings, RandNonceSource);
    let (shutdown, _receiver) = watch::channel(false);
    // Hold one receiver from the first moment, so a signal that arrives before
    // the loop subscribes still reaches a live channel.
    install_shutdown_signals(&shutdown);
    let daemon =
        Daemon::with_config_path(client, RealProbes, prepared.config, prepared.path, shutdown);
    run_with_control_plane(daemon, &socket_path, context.stderr).await
}

/// Bind the control socket, run the daemon, then stop and unlink both.
///
/// A bind failure writes the exit-2 message and stops before the loop starts.
async fn run_with_control_plane(
    daemon: Daemon,
    socket_path: &Path,
    stderr: &mut dyn io::Write,
) -> io::Result<ExitStatus> {
    let shared = daemon.shared();
    let Some(bound) = open_control(socket_path, stderr).await? else {
        return Ok(ExitStatus::Usage);
    };
    shared.set_owner_uid(bound.owner_uid());
    let server = tokio::spawn(control::serve(
        bound.clone(),
        Arc::clone(&shared),
        shared.shutdown().subscribe(),
    ));
    let status = daemon.run().await;
    // The loop also stops without a signal, after a failed startup login or at
    // the re-login limit, so tell the server to drain on every path.
    shared.request_shutdown();
    stop_server(server).await;
    if let Err(error) = bound.unlink_if_ours() {
        tracing::warn!(%error, "cannot unlink the control socket");
    }
    Ok(status)
}

/// Bind the control socket, or write the message of the exit-2 failure.
async fn open_control(
    path: &Path,
    stderr: &mut dyn io::Write,
) -> io::Result<Option<control::BoundControl>> {
    match control::bind(path).await {
        Ok(bound) => Ok(Some(bound)),
        Err(error) => {
            writeln!(
                stderr,
                "error: cannot open the control socket {}: {error}",
                path.display()
            )?;
            Ok(None)
        }
    }
}

/// Wait for the control server, whose drain is already capped by `serve`.
async fn stop_server(server: tokio::task::JoinHandle<io::Result<()>>) {
    match server.await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!(%error, "the control plane stopped with an error"),
        Err(error) => tracing::warn!(%error, "the control plane task failed"),
    }
}

#[cfg(test)]
mod tests;

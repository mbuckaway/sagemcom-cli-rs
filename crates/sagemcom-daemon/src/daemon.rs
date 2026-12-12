// SPDX-License-Identifier: MIT

//! Run the daemon startup and the monitor loop.
//!
//! [`run`] loads the one `config.toml`, takes its password, installs the log
//! subscriber, builds the API client, binds the control socket, starts the
//! control server and runs one cycle per interval through the shared runtime in
//! [`crate::state`]. The loop
//! re-logs in after an auth or session error and logs out inside the shutdown
//! deadline (`DESIGN.md` §10.6-§10.7). A bind failure exits 2 before the loop
//! starts.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sagemcom_api::{
    ApiError, ApiMode, Client, ClientConfig, EncryptionMethod, RandNonceSource, ReqwestTransport,
    TransportError,
};
use sagemcom_config::paths::Platform;
use sagemcom_config::{Config, Protocol};
use secrecy::ExposeSecret;
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};

use crate::cli::{Cli, ExitStatus, RunContext};
use crate::client::{LoginFailure, ModemClient, classify_login_error};
use crate::config::{self, Prepared};
use crate::control;
use crate::logging;
use crate::probes::{self, Probes, RealProbes};
use crate::state::{CycleOrigin, Shared, policy_config, stuck_cooldown};
use sagemcom_config::grant::{self, BundleIdentity, GrantStatus};

/// Set the cap on the logout request at shutdown (`DESIGN.md` §10.7).
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(2);
/// Set the internal deadline for the whole shutdown (`DESIGN.md` §10.7).
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(8);
/// Set the interval below which startup logs a warning (`DESIGN.md` §10.3).
const SHORT_INTERVAL_FLOOR: Duration = Duration::from_secs(30);
/// Set the consecutive re-login auth rejections that end the daemon.
const MAX_LOGIN_FAILURES: u32 = 3;
/// Set the smallest interval that the loop accepts.
const MIN_INTERVAL_SECS: u64 = 1;
/// Set the largest interval that the loop waits, matching the schema bound.
const MAX_INTERVAL_SECS: u64 = 86_400;
/// Hold the clamped fallback interval of [`next_deadline`].
const MAX_INTERVAL: Duration = Duration::from_secs(MAX_INTERVAL_SECS);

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
        config: Config,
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
        config: Config,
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
    /// Return [`ExitStatus::Authentication`] on a rejected startup login or
    /// after three consecutive re-login auth rejections, and
    /// [`ExitStatus::Success`] after a clean shutdown. A network or
    /// unreachable failure at startup or on a re-login keeps the daemon
    /// running, so the next cycle retries. A shutdown request during the
    /// startup login returns success without a logout, because no session
    /// exists yet (`DESIGN.md` §3.4).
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
            if matches!(failure, LoginFailure::Auth) {
                log_shutdown(&shared, "startup_login_failed");
                return ExitStatus::Authentication;
            }
            tracing::warn!("the daemon continues without a session; each cycle retries the login");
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

/// Load and validate the one configuration file, then take its password.
fn prepare(cli: &Cli, context: &mut RunContext<'_>) -> io::Result<PreparedOutcome> {
    match config::prepare(cli.config.as_deref(), context.env) {
        Ok(prepared) => Ok(PreparedOutcome::Ready(Box::new(prepared))),
        Err(error) => {
            writeln!(context.stderr, "error: {error}")?;
            Ok(PreparedOutcome::Exit(ExitStatus::Config))
        }
    }
}

/// Report whether the startup checks continue or stop with a status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartupVerdict {
    /// Report that the daemon may continue.
    Continue,
    /// Report that startup stops with this status.
    Exit(ExitStatus),
}

/// Hold the inputs of the startup checks.
struct StartupInputs<'a> {
    /// Set the running bundle identity.
    bundle: Option<&'a BundleIdentity>,
    /// Hold the grant record bytes, or `None` when the record is absent.
    record: Option<&'a [u8]>,
    /// Report whether the startup LAN probe reached the modem.
    reachable: bool,
}

/// Check the Local Network grant, then log the startup LAN probe.
///
/// The grant refusal exits 8. The LAN probe never stops startup: a powered-off
/// modem, an unreachable host and a missing Local Network permission all look
/// the same at the socket layer.
fn startup_checks(
    prepared: &Prepared,
    inputs: &StartupInputs<'_>,
    stderr: &mut dyn io::Write,
) -> io::Result<StartupVerdict> {
    match grant::evaluate(
        &prepared.config,
        prepared.platform,
        inputs.bundle,
        inputs.record,
    ) {
        Ok(GrantStatus::NotRequired) => {
            tracing::info!("the local network grant is not required");
        }
        Ok(GrantStatus::Allowed) => {
            tracing::debug!("the local network grant record matches the running bundle");
        }
        Err(error) => {
            writeln!(stderr, "error: {error}")?;
            return Ok(StartupVerdict::Exit(ExitStatus::Config));
        }
    }
    log_startup_probe(&prepared.config, inputs.reachable);
    Ok(StartupVerdict::Continue)
}

/// Log the startup LAN probe result and never stop startup.
fn log_startup_probe(config: &Config, reachable: bool) {
    let host_port = format!("{}:{}", config.modem.host, config.modem.port);
    if reachable {
        tracing::debug!(host_port = %host_port, "the modem answered the startup probe");
        return;
    }
    tracing::warn!(
        host_port = %host_port,
        "the modem did not answer at startup; the modem may be off, the host may be unreachable, \
         or the Local Network permission may not be granted"
    );
}

/// Resolve the app bundle that holds the running daemon binary.
fn current_bundle(env: &dyn Fn(&str) -> Option<String>) -> Option<BundleIdentity> {
    let exe = std::env::current_exe().unwrap_or_default();
    grant::bundle_identity(&exe, env)
}

/// Read the grant record, probe the modem and run the startup checks.
async fn check_startup(
    prepared: &Prepared,
    env: &dyn Fn(&str) -> Option<String>,
    stderr: &mut dyn io::Write,
) -> io::Result<StartupVerdict> {
    let bundle = current_bundle(env);
    let record = match grant::read_record_at(Path::new(&prepared.config.control.socket_path)) {
        Ok(record) => record,
        Err(error) => {
            writeln!(stderr, "error: {error}")?;
            return Ok(StartupVerdict::Exit(ExitStatus::Config));
        }
    };
    let reachable = probes::tcp_reachable(
        &prepared.config.modem.host,
        prepared.config.modem.port,
        probes::probe_timeout(prepared.config.daemon.probe_timeout_secs),
    )
    .await;
    let inputs = StartupInputs {
        bundle: bundle.as_ref(),
        record: record.as_deref(),
        reachable,
    };
    startup_checks(prepared, &inputs, stderr)
}

/// Build the API client settings from the daemon configuration and password.
fn client_config(config: &Config, password: &str) -> ClientConfig {
    ClientConfig {
        host: format!("{}:{}", config.modem.host, config.modem.port),
        user: config.modem.user.clone(),
        password: password.to_owned(),
        saltrouter_compat: config.connection.saltrouter_compat,
        authentication_method: EncryptionMethod::Sha512,
        api_mode: api_mode(config.modem.protocol),
        min_request_interval: Duration::from_millis(config.connection.min_request_interval_ms),
    }
}

/// Map one configured protocol to the API client mode.
fn api_mode(protocol: Protocol) -> ApiMode {
    match protocol {
        Protocol::Legacy => ApiMode::Legacy,
        Protocol::Rest => ApiMode::Rest,
        Protocol::Auto => ApiMode::Auto,
    }
}

/// Report a connection setting that cannot build a transport.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
enum TransportBuildError {
    /// Report a timeout that no duration can represent.
    #[error(
        "invalid configuration: `connection.timeout_secs` cannot be represented as a \
         duration; run `sagemcom config set connection.timeout_secs <seconds>` (found {found})"
    )]
    Timeout {
        /// Set the rejected value.
        found: f64,
    },
    /// Report a CA file or HTTP client that the TLS settings cannot build.
    #[error("cannot build the HTTP transport: {message}")]
    Transport {
        /// Set the transport error message.
        message: String,
    },
}

/// Build the HTTP transport from the configured connection settings.
///
/// Apply the configured timeout, the certificate authority and the insecure
/// flag exactly as the CLI does, so the `connection.*` keys take effect when
/// the daemon builds its transport.
///
/// # Errors
///
/// Return [`TransportBuildError::Timeout`] when `connection.timeout_secs`
/// cannot be represented as a duration, and [`TransportBuildError::Transport`]
/// when the CA file or the HTTP client cannot be built.
fn build_transport(config: &Config) -> Result<ReqwestTransport, TransportBuildError> {
    let connection = &config.connection;
    let timeout = Duration::try_from_secs_f64(connection.timeout_secs).map_err(|_| {
        TransportBuildError::Timeout {
            found: connection.timeout_secs,
        }
    })?;
    let mut transport = ReqwestTransport::new().map_err(|error| transport_error(&error))?;
    if !connection.ca_cert.is_empty() {
        transport = transport
            .with_ca_cert(Path::new(&connection.ca_cert))
            .map_err(|error| transport_error(&error))?;
    }
    if !connection.verify_tls {
        transport = transport.with_insecure(true);
    }
    Ok(transport.with_timeout(timeout))
}

/// Map one API transport error to the build error.
fn transport_error(error: &TransportError) -> TransportBuildError {
    TransportBuildError::Transport {
        message: error.to_string(),
    }
}

/// Return the log path that startup reports.
///
/// The sink resolves the same path from the configuration and the platform
/// default, so the startup summary names the file that is really written.
fn resolve_log_file(config: &Config, env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    logging::resolve_log_path(&config.logging, env, Platform::current())
}

/// Log the startup fields that are safe to share.
#[expect(
    clippy::too_many_arguments,
    reason = "the startup summary reports the client, the limits, the interval and the log file"
)]
fn log_startup(
    settings: &ClientConfig,
    config: &Config,
    interval: Duration,
    log_file: Option<&Path>,
) {
    let log_file = log_file.map_or_else(|| "none".to_owned(), |path| path.display().to_string());
    let socket_path = config.control.socket_path.clone();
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
        ExitStatus::Config => "config",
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
fn interval_from(config: &Config) -> Duration {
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

/// Run the loop until shutdown or the re-login auth-failure limit.
///
/// The first cycle runs at once. While the modem is quarantined as stuck the
/// loop waits out the cooldown instead of running a cycle, and it then runs
/// exactly one attempt. After each cycle the loop waits the current configured
/// interval, so an interval change applies from the next wait. A re-login that
/// fails on the network keeps the loop running; only an auth rejection counts
/// toward [`MAX_LOGIN_FAILURES`], and a network failure feeds the stuck
/// counter. The loop `try_lock`s the shared cycle lock: a tick that arrives
/// while a control check holds it is skipped, never queued, so two cycles
/// cannot overlap (`DESIGN.md` §3.4, §10.2).
async fn run_loop(shared: &Shared, shutdown: &mut watch::Receiver<bool>) -> ExitStatus {
    let mut login_failures = 0_u32;
    let mut deadline = Instant::now();
    loop {
        match wait_out_stuck(shared, shutdown).await {
            StuckWait::Idle => {}
            StuckWait::Resumed => deadline = Instant::now(),
            StuckWait::Shutdown => return ExitStatus::Success,
        }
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
        if let Some(status) = relogin_with_lock(shared, shutdown, &mut login_failures).await {
            return status;
        }
        deadline = next_deadline(shared);
    }
}

/// Re-login while holding the cycle lock and report whether the loop must stop.
///
/// The re-login and its failure count run under the cycle lock, so a stuck
/// declaration and its counter are always taken under the same lock that a
/// control check holds. The lock order stays cycle-lock-then-client everywhere.
async fn relogin_with_lock(
    shared: &Shared,
    shutdown: &mut watch::Receiver<bool>,
    failures: &mut u32,
) -> Option<ExitStatus> {
    let guard = tokio::select! {
        biased;
        () = shutdown_request(shutdown) => return Some(ExitStatus::Success),
        guard = shared.cycle_lock().lock() => guard,
    };
    let status = reauthenticate(shared, shutdown, failures).await;
    drop(guard);
    status
}

/// Report what the top-of-loop stuck guard did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StuckWait {
    /// Report that the modem is not stuck, so the tick runs.
    Idle,
    /// Report that a stuck cooldown ended, so one attempt runs at once.
    Resumed,
    /// Report that a shutdown request arrived during the cooldown.
    Shutdown,
}

/// Wait out a stuck cooldown, or report that the tick may run.
///
/// A cooldown that already expired clears the slot and resumes at once. A live
/// cooldown sleeps until its deadline inside the shutdown select, so a stop
/// request never waits for the modem.
async fn wait_out_stuck(shared: &Shared, shutdown: &mut watch::Receiver<bool>) -> StuckWait {
    let Some(until) = shared.stuck_until() else {
        return StuckWait::Idle;
    };
    if until > Instant::now() {
        tokio::select! {
            biased;
            () = shutdown_request(shutdown) => return StuckWait::Shutdown,
            () = sleep_until(until) => {}
        }
    }
    shared.resume_after_stuck();
    StuckWait::Resumed
}

/// Re-login after a cycle and report whether the loop must stop.
///
/// A successful or still-limited auth failure returns `None` and the loop
/// retries; a transport-class network failure feeds the stuck counter; an
/// unreachable failure (the modem answered, such as a lockout) keeps the loop
/// running without a count; the auth limit stops the daemon with
/// [`ExitStatus::Authentication`].
async fn reauthenticate(
    shared: &Shared,
    shutdown: &mut watch::Receiver<bool>,
    failures: &mut u32,
) -> Option<ExitStatus> {
    let outcome = tokio::select! {
        biased;
        () = shutdown_request(shutdown) => return Some(ExitStatus::Success),
        outcome = relogin(shared, failures) => outcome,
    };
    match outcome {
        ReloginOutcome::AuthFailure {
            limit_reached: true,
        } => Some(ExitStatus::Authentication),
        ReloginOutcome::NetworkFailure => {
            count_relogin_failure(shared);
            None
        }
        ReloginOutcome::LoggedIn
        | ReloginOutcome::Unreachable
        | ReloginOutcome::AuthFailure {
            limit_reached: false,
        } => None,
    }
}

/// Count one transport-class failed re-login and quarantine a stuck modem at
/// the threshold.
///
/// The caller holds the cycle lock, so the count and any stuck declaration are
/// taken under the same lock as a manual check. A cooldown of zero disables the
/// quarantine, so the loop just keeps retrying under the API-wide limiter.
fn count_relogin_failure(shared: &Shared) {
    let failures = shared.record_api_failure();
    let config = shared.config();
    let cooldown = stuck_cooldown(&config);
    if cooldown.is_zero() {
        tracing::debug!(
            failures,
            "the stuck quarantine is disabled; the daemon keeps retrying"
        );
        return;
    }
    let threshold = policy_config(&config).failure_threshold;
    if failures >= threshold {
        shared.mark_stuck(cooldown, failures);
    }
}

/// Report the result of one re-login attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReloginOutcome {
    /// Report that the modem accepted the credentials.
    LoggedIn,
    /// Report an auth rejection and whether it reached the failure limit.
    AuthFailure {
        /// Report whether the consecutive auth rejections reached the limit.
        limit_reached: bool,
    },
    /// Report a transport-class failure that feeds the stuck counter.
    NetworkFailure,
    /// Report a failure the modem answered, such as a lockout.
    Unreachable,
}

/// Re-login once and report its outcome.
///
/// Only an auth rejection counts toward [`MAX_LOGIN_FAILURES`]. A
/// transport-class failure reports [`ReloginOutcome::NetworkFailure`] and feeds
/// the stuck counter; any other failure, such as a lockout or a protocol error,
/// reports [`ReloginOutcome::Unreachable`] and leaves both counters unchanged,
/// so an answering modem never ends the daemon. A successful login resets the
/// auth counter and the stuck API failure count.
async fn relogin(shared: &Shared, failures: &mut u32) -> ReloginOutcome {
    match login(shared).await {
        Ok(()) => {
            *failures = 0;
            shared.reset_api_failures();
            tracing::info!("the re-login succeeded");
            ReloginOutcome::LoggedIn
        }
        Err(error) => {
            let failure = classify_login_error(&error);
            match failure {
                LoginFailure::Auth => {
                    *failures = failures.saturating_add(1);
                    let limit_reached = *failures >= MAX_LOGIN_FAILURES;
                    tracing::warn!(failures = *failures, %error, "the re-login failed");
                    ReloginOutcome::AuthFailure { limit_reached }
                }
                LoginFailure::Network => {
                    tracing::warn!(
                        ?failure,
                        %error,
                        "the re-login failed; the daemon keeps running"
                    );
                    ReloginOutcome::NetworkFailure
                }
                LoginFailure::Unreachable => {
                    tracing::warn!(
                        ?failure,
                        %error,
                        "the re-login failed; the daemon keeps running"
                    );
                    ReloginOutcome::Unreachable
                }
            }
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

/// Log out, unless the modem is stuck or a second shutdown request skips the
/// wait.
async fn shutdown_sequence(shared: &Shared, shutdown: &mut watch::Receiver<bool>) {
    if shared.is_stuck() {
        tracing::debug!("the modem API is stuck; the logout is skipped");
        return;
    }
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
    // Install the subscriber only after the configuration loads, so a config
    // error goes to stderr where launchd and systemd capture it.
    logging::install(&prepared.config, context.env);
    if let StartupVerdict::Exit(status) =
        check_startup(&prepared, context.env, context.stderr).await?
    {
        return Ok(status);
    }
    let transport = match build_transport(&prepared.config) {
        Ok(transport) => transport,
        Err(error) => {
            writeln!(context.stderr, "error: {error}")?;
            return Ok(ExitStatus::Config);
        }
    };
    let settings = client_config(&prepared.config, prepared.password.expose_secret());
    log_startup(
        &settings,
        &prepared.config,
        interval_from(&prepared.config),
        resolve_log_file(&prepared.config, context.env).as_deref(),
    );
    let socket_path = PathBuf::from(&prepared.config.control.socket_path);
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
    // The loop also stops without a signal, after a rejected startup login or
    // at the re-login auth-failure limit, so tell the server to drain on every
    // path.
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

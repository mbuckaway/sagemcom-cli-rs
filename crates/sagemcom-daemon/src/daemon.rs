// SPDX-License-Identifier: MIT

//! Run the daemon startup and the monitor loop.
//!
//! [`run`] loads the strict configuration, loads the password, builds the API
//! client and logs in once. [`Daemon`] then runs one cycle per interval without
//! overlap, re-logs in after an auth or session error, and logs out inside the
//! shutdown deadline (`DESIGN.md` §10.6-§10.7).

use std::io;
use std::time::Duration;

use sagemcom_api::{
    ApiError, ApiMode, Client, ClientConfig, EncryptionMethod, RandNonceSource, ReqwestTransport,
    WanStatus,
};
use secrecy::{ExposeSecret, SecretString};
use tokio::sync::watch;
use tokio::time::{Instant, MissedTickBehavior};

use crate::cli::{Cli, ExitStatus, RunContext};
use crate::client::{LoginFailure, ModemClient, classify_login_error};
use crate::config::{self, DaemonConfig};
use crate::ladder::{self, LadderInput, LadderOutcome, WanOutcome, outcome_from_status};
use crate::policy::{self, Decision, Policy, PolicyConfig};
use crate::probes::{LinkStatus, ProbeError, Probes, RealProbes};

/// Set the cap on the logout request at shutdown (`DESIGN.md` §10.7).
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(2);
/// Set the internal deadline for the whole shutdown (`DESIGN.md` §10.7).
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(8);
/// Set the interval below which startup logs a warning (`DESIGN.md` §10.3).
const SHORT_INTERVAL_FLOOR: Duration = Duration::from_secs(30);
/// Set the consecutive re-login failures that end the daemon.
const MAX_LOGIN_FAILURES: u32 = 3;
/// Set the smallest interval that `tokio::time::interval` accepts.
const MIN_INTERVAL_SECS: u64 = 1;

/// Hold the loaded startup inputs.
struct Prepared {
    /// Hold the validated configuration.
    config: DaemonConfig,
    /// Hold the password until the client settings copy it.
    password: SecretString,
}

/// Report whether startup may continue or must stop.
enum PreparedOutcome {
    /// Report that the daemon may log in.
    Ready(Prepared),
    /// Report that startup stops with this status.
    Exit(ExitStatus),
}

/// Run one cycle around one modem client and one probe set.
///
/// The daemon owns the client and the probes in one task. The test suite
/// builds both from recording fakes; [`run`] builds them from the HTTP
/// transport and the host probes.
#[derive(Debug)]
pub struct Daemon<C: ModemClient, P: Probes> {
    /// Hold the modem client.
    client: C,
    /// Hold the probe set.
    probes: P,
    /// Hold the validated configuration.
    config: DaemonConfig,
    /// Watch the shutdown trigger.
    shutdown: watch::Receiver<bool>,
}

impl<C: ModemClient, P: Probes> Daemon<C, P> {
    /// Build a daemon from a client, a probe set, a validated configuration
    /// and a shutdown channel.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "a constructor takes the four independent startup inputs"
    )]
    pub fn new(
        client: C,
        probes: P,
        config: DaemonConfig,
        shutdown: watch::Receiver<bool>,
    ) -> Self {
        Self {
            client,
            probes,
            config,
            shutdown,
        }
    }

    /// Log in once, run the loop until shutdown, then log out.
    ///
    /// Return [`ExitStatus::Authentication`] after three consecutive re-login
    /// failures, [`ExitStatus::Network`] when the startup login cannot reach a
    /// usable modem, and [`ExitStatus::Success`] after a clean shutdown. A
    /// shutdown request during the startup login returns success without a
    /// logout, because no session exists yet (`DESIGN.md` §3.4).
    #[must_use]
    pub async fn run(mut self) -> ExitStatus {
        let login = tokio::select! {
            biased;
            () = shutdown_request(&mut self.shutdown) => return ExitStatus::Success,
            result = self.client.login() => result,
        };
        if let Err(error) = login {
            let failure = classify_login_error(&error);
            tracing::warn!(?failure, %error, "the startup login failed");
            return startup_status(failure);
        }
        let interval = tick_interval(&self.config);
        if interval < SHORT_INTERVAL_FLOOR {
            tracing::warn!(
                interval_secs = interval.as_secs(),
                floor_secs = SHORT_INTERVAL_FLOOR.as_secs(),
                "the cycle interval is shorter than one cycle may take"
            );
        }
        let status = {
            let mut cycle = Cycle::new(&mut self.client, &self.probes, &self.config);
            run_loop(&mut cycle, &mut self.shutdown, interval).await
        };
        shutdown_client(&mut self.client, &mut self.shutdown).await;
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
        Ok(password) => Ok(PreparedOutcome::Ready(Prepared {
            config: loaded.config,
            password,
        })),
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

/// Log the startup fields that are safe to share.
fn log_startup(config: &ClientConfig, interval: Duration) {
    tracing::info!(
        host = %config.host,
        user = %config.user,
        interval_secs = interval.as_secs(),
        "starting the daemon"
    );
}

/// Return the cycle interval, kept positive for a directly built daemon.
fn tick_interval(config: &DaemonConfig) -> Duration {
    let secs = u64::try_from(config.daemon.interval_secs).unwrap_or(MIN_INTERVAL_SECS);
    Duration::from_secs(secs.max(MIN_INTERVAL_SECS))
}

/// Map one startup login failure to its exit status.
fn startup_status(failure: LoginFailure) -> ExitStatus {
    match failure {
        LoginFailure::Auth => ExitStatus::Authentication,
        LoginFailure::Network | LoginFailure::Unreachable => ExitStatus::Network,
    }
}

/// Report what one cycle observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CycleOutcome {
    /// Report that the cycle finished its work.
    Finished,
    /// Report that the cycle needs one re-login.
    Relogin,
}

/// Run the loop until shutdown or a re-login failure limit.
async fn run_loop<C: ModemClient, P: Probes>(
    cycle: &mut Cycle<'_, C, P>,
    shutdown: &mut watch::Receiver<bool>,
    interval: Duration,
) -> ExitStatus {
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut login_failures = 0_u32;
    loop {
        tokio::select! {
            biased;
            _ = shutdown.changed() => return ExitStatus::Success,
            _ = ticker.tick() => {}
        }
        // The cycle is awaited inline, so the tick is polled only between
        // cycles. With `MissedTickBehavior::Delay` a tick that arrives during
        // a cycle is coalesced into the next one, never queued: two cycles
        // cannot overlap. RE12's `POST /v1/check` adds the shared lock when a
        // control request can start a cycle (`DESIGN.md` §3.4).
        let outcome = tokio::select! {
            biased;
            _ = shutdown.changed() => return ExitStatus::Success,
            outcome = cycle.run(Instant::now()) => outcome,
        };
        if outcome != CycleOutcome::Relogin {
            continue;
        }
        let limit = tokio::select! {
            biased;
            _ = shutdown.changed() => return ExitStatus::Success,
            limit = cycle.relogin(&mut login_failures) => limit,
        };
        if limit {
            return ExitStatus::Authentication;
        }
    }
}

/// Wait until the daemon receives a shutdown request.
///
/// A receiver whose sender is already gone reports the error on every poll, so
/// waiting would spin; pend instead, because no further request can arrive.
async fn shutdown_request(shutdown: &mut watch::Receiver<bool>) {
    if shutdown.changed().await.is_ok() {
        return;
    }
    std::future::pending::<()>().await;
}

/// Report why one cycle step stopped early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepError {
    /// Report a call that needs one re-login and counts nothing.
    Relogin,
    /// Report a transport failure that counts one failure.
    Transport,
    /// Report a probe that cannot run and counts nothing.
    Probe,
}

/// Hold the inputs and the policy of one cycle loop.
struct Cycle<'a, C: ModemClient, P: Probes> {
    /// Hold the modem client.
    client: &'a mut C,
    /// Hold the probe set.
    probes: &'a P,
    /// Hold the validated configuration.
    config: &'a DaemonConfig,
    /// Hold the failures and reboots that the cycle observed.
    policy: Policy,
    /// Hold the policy values derived from the configuration.
    policy_config: PolicyConfig,
}

impl<'a, C: ModemClient, P: Probes> Cycle<'a, C, P> {
    /// Build one cycle state from a client, a probe set and a configuration.
    fn new(client: &'a mut C, probes: &'a P, config: &'a DaemonConfig) -> Self {
        Self {
            client,
            probes,
            config,
            policy: Policy::new(),
            policy_config: policy_config(config),
        }
    }

    /// Run one cycle body and report whether it needs a re-login.
    ///
    /// The steps follow `DESIGN.md` §10.2: link, modem, WAN status, sites, then
    /// one ladder decision. A cycle counts at most one failure and never counts
    /// a probe that cannot run.
    async fn run(&mut self, now: Instant) -> CycleOutcome {
        let Some(link) = self.link() else {
            return CycleOutcome::Finished;
        };
        if link == LinkStatus::Down {
            tracing::debug!("the local link is down; the cycle is skipped");
            return CycleOutcome::Finished;
        }
        if !self.modem().await {
            tracing::warn!("the modem does not answer; the cycle counts one failure");
            self.count_failure(now).await;
            return CycleOutcome::Finished;
        }
        let wan = match self.wan_step(now).await {
            Ok(wan) => wan,
            Err(outcome) => return outcome,
        };
        let Some(sites) = self.site_step().await else {
            return CycleOutcome::Finished;
        };
        match ladder::decide(LadderInput {
            link,
            modem: true,
            wan,
            sites,
        }) {
            LadderOutcome::Failure => self.count_failure(now).await,
            LadderOutcome::Success => self.policy.record_success(),
            LadderOutcome::Skip => {}
        }
        CycleOutcome::Finished
    }

    /// Read the link, or report that the probe cannot run.
    fn link(&self) -> Option<LinkStatus> {
        self.probes
            .link(&self.config.daemon.interface)
            .map_err(|error| probe_step(&error))
            .ok()
    }

    /// Return whether the modem answers on its configured port.
    async fn modem(&self) -> bool {
        self.probes
            .modem(
                &self.config.modem.host,
                modem_port(self.config),
                probe_timeout(self.config),
            )
            .await
    }

    /// Run the WAN step, or report the cycle outcome that ends it early.
    async fn wan_step(&mut self, now: Instant) -> Result<WanOutcome, CycleOutcome> {
        match wan_outcome(self.client.wan_status().await) {
            Ok(wan) => Ok(wan),
            Err(StepError::Relogin) => Err(CycleOutcome::Relogin),
            // `wan_outcome` reports every other API error as a transport failure.
            Err(_counted) => {
                tracing::warn!("the WAN status call failed; the cycle counts one failure");
                self.count_failure(now).await;
                Err(CycleOutcome::Finished)
            }
        }
    }

    /// Run the site step, or report that the probe cannot run.
    async fn site_step(&self) -> Option<bool> {
        self.probes
            .sites(&self.config.probes.sites, probe_timeout(self.config))
            .await
            .map_err(|error| probe_step(&error))
            .ok()
    }

    /// Run one re-login and report whether the failure limit is reached.
    async fn relogin(&mut self, failures: &mut u32) -> bool {
        match self.client.login().await {
            Ok(()) => {
                *failures = 0;
                false
            }
            Err(error) => {
                *failures = failures.saturating_add(1);
                tracing::warn!(failures = *failures, %error, "the re-login failed");
                *failures >= MAX_LOGIN_FAILURES
            }
        }
    }

    /// Record one failure, then let the policy decide whether to reboot.
    async fn count_failure(&mut self, now: Instant) {
        self.policy.record_failure(now);
        tracing::warn!(
            failures = self.policy.consecutive_failures(),
            threshold = self.policy_config.failure_threshold,
            "the cycle recorded one failure"
        );
        let decision = policy::decide(now, &self.policy, &self.policy_config);
        self.maybe_reboot(decision, now).await;
    }

    /// Run the reboot that the pure policy allowed.
    ///
    /// The actuator has no transport of its own: it records the attempt and
    /// calls the client exactly once on [`Decision::Reboot`], and never retries
    /// a failed call. Recording before the call means a post-send I/O error
    /// still starts the cooldown, so the next failing cycle cannot send a
    /// second reboot (`DESIGN.md` §10.2-§10.3, §15.4).
    async fn maybe_reboot(&mut self, decision: Decision, now: Instant) {
        match decision {
            Decision::None => {}
            Decision::SkipCooldown => {
                tracing::info!(
                    cooldown_secs = self.policy_config.cooldown.as_secs(),
                    "a reboot is suppressed by the cooldown"
                );
            }
            Decision::SkipCap => {
                tracing::warn!(
                    max_reboots = self.policy_config.max_reboots,
                    "a reboot is suppressed by the rolling cap"
                );
            }
            Decision::Reboot => {
                tracing::warn!(
                    failures = self.policy.consecutive_failures(),
                    cooldown_secs = self.policy_config.cooldown.as_secs(),
                    "rebooting the modem after repeated failures"
                );
                // Record the attempt before the call: a post-send I/O error can
                // mean the modem rebooted anyway, and the cooldown must stop
                // the next failing cycle from sending a second reboot.
                self.policy.record_reboot(now, &self.policy_config);
                if let Err(error) = self.client.reboot().await {
                    tracing::error!(%error, "the reboot request failed; it is not retried");
                }
            }
        }
    }
}

/// Log one probe failure and map it to the step that counts nothing.
fn probe_step(error: &ProbeError) -> StepError {
    tracing::warn!(%error, "a probe cannot run; the cycle counts nothing");
    StepError::Probe
}

/// Map one WAN status result to the ladder outcome.
///
/// A REST-only firmware reports `NotSupportedInRest`, and a firmware without
/// the WAN path reports `UnknownPath`; both mean the status is unavailable, so
/// they are [`WanOutcome::Unknown`] rather than a transport fault. An auth or
/// session error propagates for one re-login; every other API error is a
/// transport failure (`DESIGN.md` §10.2 rule 4).
fn wan_outcome(result: Result<WanStatus, ApiError>) -> Result<WanOutcome, StepError> {
    match result {
        Ok(status) => Ok(outcome_from_status(&status.status)),
        Err(ApiError::NotSupportedInRest(_) | ApiError::UnknownPath(_)) => Ok(WanOutcome::Unknown),
        Err(error) if error.is_relogin_trigger() => Err(StepError::Relogin),
        Err(_error) => Err(StepError::Transport),
    }
}

/// Build the pure policy configuration from the validated daemon settings.
///
/// An out-of-range value must never make the policy more eager than the
/// configuration: a threshold or cap that does not fit `u32` becomes `u32::MAX`
/// rather than a small number. `probe_timeout` and `tick_interval` keep their
/// positive clamps, because zero would disable the guard they configure.
fn policy_config(config: &DaemonConfig) -> PolicyConfig {
    PolicyConfig {
        failure_threshold: u32::try_from(config.daemon.failure_threshold).unwrap_or(u32::MAX),
        cooldown: Duration::from_secs(
            u64::try_from(config.daemon.reboot_cooldown_secs).unwrap_or(0),
        ),
        max_reboots: u32::try_from(config.daemon.max_reboots_per_day).unwrap_or(u32::MAX),
    }
}

/// Return the probe timeout, kept positive for a directly built daemon.
fn probe_timeout(config: &DaemonConfig) -> Duration {
    let secs = u64::try_from(config.daemon.probe_timeout_secs).unwrap_or(1);
    Duration::from_secs(secs.max(1))
}

/// Return the modem port, kept in range for a directly built daemon.
fn modem_port(config: &DaemonConfig) -> u16 {
    u16::try_from(config.modem.port).unwrap_or(u16::MAX)
}

/// Log out inside the shutdown deadline.
async fn shutdown_client<C: ModemClient>(client: &mut C, shutdown: &mut watch::Receiver<bool>) {
    let sequence = shutdown_sequence(client, shutdown);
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
async fn shutdown_sequence<C: ModemClient>(client: &mut C, shutdown: &mut watch::Receiver<bool>) {
    let logout = async {
        match tokio::time::timeout(LOGOUT_TIMEOUT, client.logout()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!(%error, "the logout failed"),
            Err(_) => tracing::warn!("the logout timed out"),
        }
    };
    tokio::pin!(logout);
    tokio::select! {
        biased;
        _ = shutdown.changed() => {
            tracing::info!("a second shutdown request skips the logout wait");
        }
        () = &mut logout => {}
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

/// Load the startup inputs, build the modem client and run the monitor loop.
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
        PreparedOutcome::Ready(prepared) => prepared,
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
    log_startup(&settings, tick_interval(&prepared.config));
    let client = Client::new(transport, settings, RandNonceSource);
    let (sender, receiver) = watch::channel(false);
    install_shutdown_signals(&sender);
    Ok(Daemon::new(client, RealProbes, prepared.config, receiver)
        .run()
        .await)
}

#[cfg(test)]
mod tests;

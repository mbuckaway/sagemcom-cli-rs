// SPDX-License-Identifier: MIT

use std::collections::VecDeque;
use std::error::Error;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clap::Parser;
use sagemcom_api::{ApiError, BoxFuture, WanStats, WanStatus};
use sagemcom_config::{Config, HiddenString, template};
use secrecy::ExposeSecret;
use tempfile::TempDir;
use tokio::sync::watch;
use tokio::time::Instant;

use super::{
    Daemon, LOGOUT_TIMEOUT, Prepared, PreparedOutcome, ReloginOutcome, SHUTDOWN_DEADLINE,
    StartupInputs, StartupVerdict, TransportBuildError, build_transport, client_config,
    interval_from, log_startup, log_startup_probe, next_deadline, prepare, relogin,
    resolve_log_file, run_with_control_plane, shutdown_reason, shutdown_request, startup_checks,
};
use crate::cli::{Cli, ExitStatus, RunContext};
use crate::client::ModemClient;
use crate::policy::{Decision, decide};
use crate::probes::{LinkStatus, ProbeError, Probes};
use crate::state::{CycleOrigin, Shared, StepState, policy_config};
use crate::test_util::capture_logs;
use sagemcom_config::grant::{BUNDLE_ID, BundleIdentity, GrantStatus};
use sagemcom_config::paths::Platform;
use secrecy::SecretString;

/// Hold the calls that one recording client saw.
#[derive(Debug, Default)]
struct Record {
    /// Count the `login` calls.
    logins: u32,
    /// Count the `logout` calls.
    logouts: u32,
    /// Count the `wan_status` calls.
    wan_calls: u32,
    /// Count the `reboot` calls.
    reboots: u32,
    /// Hold the instant of each `wan_status` call, in call order.
    wan_times: Vec<Instant>,
}

/// Script one response of the recording client.
#[derive(Debug)]
enum Script<T> {
    /// Return the value at once.
    Return(T),
    /// Wait on the paused clock, then return the value.
    Delay(Duration, T),
    /// Never resolve, so a shutdown path must cancel it.
    Pending,
}

/// Record each modem call and replay the scripted results.
#[derive(Debug)]
struct RecordingClient {
    /// Hold the shared call counters.
    record: Arc<Mutex<Record>>,
    /// Hold the scripted login results.
    login_scripts: VecDeque<Script<Result<(), ApiError>>>,
    /// Hold the scripted logout results.
    logout_scripts: VecDeque<Script<Result<(), ApiError>>>,
    /// Hold the scripted WAN results.
    wan_scripts: VecDeque<Script<Result<WanStatus, ApiError>>>,
    /// Hold the scripted reboot results.
    reboot_scripts: VecDeque<Script<Result<(), ApiError>>>,
}

impl RecordingClient {
    /// Build a client that shares one record with the caller.
    fn new(record: Arc<Mutex<Record>>) -> Self {
        Self {
            record,
            login_scripts: VecDeque::new(),
            logout_scripts: VecDeque::new(),
            wan_scripts: VecDeque::new(),
            reboot_scripts: VecDeque::new(),
        }
    }
}

/// Return the scripted value, or wait or return the fallback when none is left.
async fn resolve<T>(script: Option<Script<T>>, fallback: T) -> T {
    match script.unwrap_or(Script::Return(fallback)) {
        Script::Return(value) => value,
        Script::Delay(duration, value) => {
            tokio::time::sleep(duration).await;
            value
        }
        Script::Pending => std::future::pending().await,
    }
}

impl ModemClient for RecordingClient {
    fn login(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            {
                let mut record = self.record.lock().expect("the record lock is not poisoned");
                record.logins += 1;
            }
            resolve(self.login_scripts.pop_front(), Ok(())).await
        })
    }

    fn logout(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            {
                let mut record = self.record.lock().expect("the record lock is not poisoned");
                record.logouts += 1;
            }
            resolve(self.logout_scripts.pop_front(), Ok(())).await
        })
    }

    fn wan_status(&mut self) -> BoxFuture<'_, Result<WanStatus, ApiError>> {
        Box::pin(async move {
            {
                let mut record = self.record.lock().expect("the record lock is not poisoned");
                record.wan_calls += 1;
                record.wan_times.push(Instant::now());
            }
            resolve(self.wan_scripts.pop_front(), Ok(wan_up())).await
        })
    }

    fn reboot(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            {
                let mut record = self.record.lock().expect("the record lock is not poisoned");
                record.reboots += 1;
            }
            resolve(self.reboot_scripts.pop_front(), Ok(())).await
        })
    }
}

/// Build a recording client and the handle that reads its counters.
fn recording() -> (RecordingClient, Arc<Mutex<Record>>) {
    let record = Arc::new(Mutex::new(Record::default()));
    (RecordingClient::new(Arc::clone(&record)), record)
}

/// Hold the calls that one fake probe set saw.
#[derive(Debug, Default)]
struct ProbeRecord {
    /// Count the link probes.
    links: u32,
    /// Count the modem probes.
    modems: u32,
    /// Count the site probes.
    site_calls: u32,
}

/// Record each probe call and replay the scripted results.
#[derive(Debug, Clone)]
struct FakeProbes {
    /// Hold the shared probe counters.
    record: Arc<Mutex<ProbeRecord>>,
    /// Report the link result.
    link: Result<LinkStatus, ProbeError>,
    /// Report the modem result.
    modem: bool,
    /// Wait before the modem result, so a slow step can be observed.
    modem_delay: Option<Duration>,
    /// Report the site result.
    sites: Result<bool, ProbeError>,
}

impl FakeProbes {
    /// Build a probe set whose four steps all pass.
    fn up() -> Self {
        Self {
            record: Arc::new(Mutex::new(ProbeRecord::default())),
            link: Ok(LinkStatus::Up),
            modem: true,
            modem_delay: None,
            sites: Ok(true),
        }
    }
}

impl Probes for FakeProbes {
    fn link(&self, _interface: &str) -> Result<LinkStatus, ProbeError> {
        {
            let mut record = self
                .record
                .lock()
                .expect("the probe record lock is not poisoned");
            record.links += 1;
        }
        self.link.clone()
    }

    fn modem<'a>(&'a self, _host: &'a str, _port: u16, _timeout: Duration) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            {
                let mut record = self
                    .record
                    .lock()
                    .expect("the probe record lock is not poisoned");
                record.modems += 1;
            }
            if let Some(delay) = self.modem_delay {
                tokio::time::sleep(delay).await;
            }
            self.modem
        })
    }

    fn sites(
        &self,
        _sites: &[String],
        _timeout: Duration,
    ) -> BoxFuture<'_, Result<bool, ProbeError>> {
        Box::pin(async move {
            {
                let mut record = self
                    .record
                    .lock()
                    .expect("the probe record lock is not poisoned");
                record.site_calls += 1;
            }
            self.sites.clone()
        })
    }
}

/// Return the probe counters as `(links, modems, site_calls)`.
fn probe_counts(record: &Mutex<ProbeRecord>) -> (u32, u32, u32) {
    let record = record
        .lock()
        .expect("the probe record lock is not poisoned");
    (record.links, record.modems, record.site_calls)
}

/// Build a valid configuration with a one-second interval.
fn config() -> Config {
    let mut config = Config::default();
    config.daemon.interval_secs = 1;
    config.modem.host = "192.168.1.1".to_owned();
    config
}

/// Return a WAN status with the live fixture's `UP` value.
fn wan_up() -> WanStatus {
    WanStatus {
        status: "UP".to_owned(),
        ifname: None,
        last_change_secs: None,
        ipv4: Vec::new(),
        ipv6: Vec::new(),
        ipv6_prefixes: Vec::new(),
        stats: WanStats::default(),
    }
}

/// Return a shutdown sender that never fires.
fn closed_shutdown() -> watch::Sender<bool> {
    let (sender, _receiver) = watch::channel(false);
    sender
}

/// Return the driver trigger and the sender that the daemon holds.
fn shutdown_pair() -> (watch::Sender<bool>, watch::Sender<bool>) {
    let (sender, _receiver) = watch::channel(false);
    (sender.clone(), sender)
}

/// Run one daemon until the driver fires the shutdown trigger.
///
/// # Errors
///
/// Return an error when the daemon stops before the trigger fires.
async fn run_for(
    daemon: Daemon,
    shutdown: watch::Sender<bool>,
    millis: u64,
) -> io::Result<ExitStatus> {
    let run = daemon.run();
    let driver = async {
        tokio::time::sleep(Duration::from_millis(millis)).await;
        shutdown
            .send(true)
            .map_err(|_| io::Error::other("the daemon stopped before the trigger"))
    };
    let (status, trigger) = tokio::join!(run, driver);
    trigger?;
    Ok(status)
}

/// Script one auth error on the WAN call and on the re-login.
fn script_auth_failure(client: &mut RecordingClient) {
    client
        .login_scripts
        .push_back(Script::Return(Err(ApiError::Authentication(
            "no".to_owned(),
        ))));
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::Authentication(
            "expired".to_owned(),
        ))));
}

/// Script one timed-out login on the WAN call and a connection error on the
/// re-login that follows.
fn script_network_relogin_failure(client: &mut RecordingClient) {
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::LoginTimeout)));
    client
        .login_scripts
        .push_back(Script::Return(Err(ApiError::Connection(
            "refused".to_owned(),
        ))));
}

/// Script one expired session and a lockout reply on the re-login that follows.
///
/// A lockout is a non-transport class, so it must not feed the stuck counter.
fn script_unreachable_relogin_failure(client: &mut RecordingClient) {
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::InvalidSession(
            "gone".to_owned(),
        ))));
    client
        .login_scripts
        .push_back(Script::Return(Err(ApiError::LoginRetry(
            "locked".to_owned(),
        ))));
}

/// Script `count` consecutive WAN timeouts.
fn script_wan_timeouts(client: &mut RecordingClient, count: usize) {
    for _ in 0..count {
        client
            .wan_scripts
            .push_back(Script::Return(Err(ApiError::Timeout)));
    }
}

/// Script one invalid session and one unreachable re-login.
fn script_stuck_relogin_failure(client: &mut RecordingClient) {
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::InvalidSession(
            "gone".to_owned(),
        ))));
    client
        .login_scripts
        .push_back(Script::Return(Err(ApiError::Connection(
            "refused".to_owned(),
        ))));
}

/// Return the counters that one record holds.
fn counts(record: &Mutex<Record>) -> (u32, u32, u32, u32) {
    let record = record.lock().expect("the record lock is not poisoned");
    (
        record.logins,
        record.logouts,
        record.wan_calls,
        record.reboots,
    )
}

/// Return the instants of the WAN calls that one record saw.
fn wan_times(record: &Mutex<Record>) -> Vec<Instant> {
    record
        .lock()
        .expect("the record lock is not poisoned")
        .wan_times
        .clone()
}

#[tokio::test]
async fn test_daemon_login_auth_error_exits_three() {
    // Arrange
    let (mut client, record) = recording();
    client
        .login_scripts
        .push_back(Script::Return(Err(ApiError::Authentication(
            "rejected".to_owned(),
        ))));

    // Act
    let status = Daemon::new(client, FakeProbes::up(), config(), closed_shutdown())
        .run()
        .await;

    // Assert
    assert_eq!(status, ExitStatus::Authentication);
    assert_eq!(counts(&record), (1, 0, 0, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_login_network_error_keeps_running() {
    // Arrange — the startup login cannot reach the modem.
    let (mut client, record) = recording();
    client
        .login_scripts
        .push_back(Script::Return(Err(ApiError::Connection(
            "refused".to_owned(),
        ))));
    let (shutdown, daemon) = shutdown_pair();

    // Act — two cycles run before the shutdown trigger fires.
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        1_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — it kept running, read the WAN status twice and logged out.
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (1, 1, 2, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_login_protocol_error_keeps_running() {
    // Arrange — the startup login gets a reply it cannot decode.
    let (mut client, record) = recording();
    client
        .login_scripts
        .push_back(Script::Return(Err(ApiError::Protocol(
            "undecodable reply".to_owned(),
        ))));
    let (shutdown, daemon) = shutdown_pair();

    // Act — two cycles run before the shutdown trigger fires.
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        1_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — it kept running, read the WAN status twice and logged out.
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (1, 1, 2, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_login_timeout_keeps_running() {
    // Arrange — the startup login times out, which is transient.
    let (mut client, record) = recording();
    client
        .login_scripts
        .push_back(Script::Return(Err(ApiError::LoginTimeout)));
    let (shutdown, daemon) = shutdown_pair();

    // Act — two cycles run before the shutdown trigger fires.
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        1_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — it kept running, read the WAN status twice and logged out.
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (1, 1, 2, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_shutdown_during_startup_login_skips_logout() {
    // Arrange — the startup login never returns.
    let (mut client, record) = recording();
    client.login_scripts.push_back(Script::Pending);
    let (shutdown, daemon) = shutdown_pair();

    // Act — the trigger fires while the startup login is pending.
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        100,
    )
    .await
    .expect("the shutdown trigger must fire");

    // Assert — success without a logout, because no session exists yet.
    assert_eq!(
        (status, counts(&record)),
        (ExitStatus::Success, (1, 0, 0, 0))
    );
}

#[tokio::test(start_paused = true)]
async fn test_daemon_relogin_does_not_count_a_failure() {
    // Arrange
    let (mut client, record) = recording();
    client.login_scripts.push_back(Script::Return(Ok(())));
    client.login_scripts.push_back(Script::Return(Ok(())));
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::Authentication(
            "expired".to_owned(),
        ))));
    client.wan_scripts.push_back(Script::Return(Ok(wan_up())));
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        1_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (2, 1, 2, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_relogin_success_resets_the_failure_count() {
    // Arrange
    let (mut client, record) = recording();
    client.login_scripts.push_back(Script::Return(Ok(())));
    script_auth_failure(&mut client);
    script_auth_failure(&mut client);
    client.login_scripts.push_back(Script::Return(Ok(())));
    script_auth_failure(&mut client);
    script_auth_failure(&mut client);
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        3_500,
    )
    .await
    .expect("the reset must keep the daemon up");

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (5, 1, 4, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_three_relogin_failures_exit_three() {
    // Arrange
    let (mut client, record) = recording();
    client.login_scripts.push_back(Script::Return(Ok(())));
    script_auth_failure(&mut client);
    script_auth_failure(&mut client);
    script_auth_failure(&mut client);
    let (_shutdown, daemon) = shutdown_pair();

    // Act
    let status = Daemon::new(client, FakeProbes::up(), config(), daemon)
        .run()
        .await;

    // Assert
    assert_eq!(status, ExitStatus::Authentication);
    assert_eq!(counts(&record), (4, 1, 3, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_network_relogin_never_exits() {
    // Arrange — a successful startup login, then five cycles whose re-login
    // cannot reach the modem. A WAN login timeout is a re-login trigger.
    let (mut client, record) = recording();
    client.login_scripts.push_back(Script::Return(Ok(())));
    script_network_relogin_failure(&mut client);
    script_network_relogin_failure(&mut client);
    script_network_relogin_failure(&mut client);
    script_network_relogin_failure(&mut client);
    script_network_relogin_failure(&mut client);
    let mut config = config();
    config.daemon.stuck_modem_cooldown_secs = 0;
    let (shutdown, daemon) = shutdown_pair();

    // Act — more than three network re-login failures, then the trigger fires.
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config, daemon),
        shutdown,
        4_500,
    )
    .await
    .expect("more than three network re-logins must keep the daemon up");

    // Assert — the daemon is still alive at the trigger.
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (6, 1, 5, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_stuck_quarantine_lasts_the_configured_cooldown() {
    // Arrange — the modem answers its TCP probe, but every WAN call times out.
    let (capture, _guard) = capture_logs();
    let (mut client, record) = recording();
    script_wan_timeouts(&mut client, 6);
    let mut config = config();
    config.daemon.failure_threshold = 5;
    config.daemon.stuck_modem_cooldown_secs = 21_600;
    config.daemon.reboot_cooldown_secs = 0;
    let (shutdown, daemon) = shutdown_pair();
    let start = Instant::now();

    // Act — five failing cycles quarantine the modem for six hours.
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config, daemon),
        shutdown,
        21_606_000,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — no reboot, no call before the cooldown ends and exactly one
    // attempt after it.
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record).3, 0);
    let times = wan_times(&record);
    assert_eq!(times.len(), 6, "one attempt per cooldown");
    // The first five attempts run on consecutive one-second ticks. The fifth
    // marks the modem stuck at t = 4 s, so the sixth attempt runs exactly at
    // the cooldown boundary, 21 600 s later.
    let offsets = times.iter().map(|time| *time - start).collect::<Vec<_>>();
    assert_eq!(
        offsets,
        vec![
            Duration::ZERO,
            Duration::from_secs(1),
            Duration::from_secs(2),
            Duration::from_secs(3),
            Duration::from_secs(4),
            Duration::from_secs(21_604),
        ],
        "the attempts must run on the scheduled ticks and the cooldown boundary"
    );
    let text = capture.text();
    assert!(
        text.contains("the modem API is stuck"),
        "the stuck declaration is logged: {text}"
    );
    assert!(text.contains("failures=5"), "the count: {text}");
    assert!(text.contains("threshold=5"), "the threshold: {text}");
    assert!(text.contains("stuck_secs=21600"), "the cooldown: {text}");
    assert!(text.contains("resume_after="), "the resume time: {text}");
}

#[tokio::test(start_paused = true)]
async fn test_daemon_stuck_cooldown_zero_disables_quarantine() {
    // Arrange — a zero cooldown keeps the pre-existing reboot ladder.
    let (capture, _guard) = capture_logs();
    let (mut client, record) = recording();
    script_wan_timeouts(&mut client, 3);
    let mut config = config();
    config.daemon.failure_threshold = 1;
    config.daemon.stuck_modem_cooldown_secs = 0;
    config.daemon.reboot_cooldown_secs = 0;
    let (shutdown, daemon) = shutdown_pair();

    // Act — two failing cycles reach the threshold each time.
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config, daemon),
        shutdown,
        1_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — the threshold reboot attempt still runs and nothing quarantines.
    assert_eq!(status, ExitStatus::Success);
    let (_, _, wan_calls, reboots) = counts(&record);
    assert_eq!((wan_calls, reboots), (2, 2));
    let text = capture.text();
    assert!(
        !text.contains("the modem API is stuck"),
        "a disabled quarantine logs no stuck line: {text}"
    );
}

#[tokio::test(start_paused = true)]
async fn test_daemon_stuck_from_failed_relogin() {
    // Arrange — the WAN call reports an invalid session and every re-login
    // cannot reach the modem.
    let (capture, _guard) = capture_logs();
    let (mut client, record) = recording();
    client.login_scripts.push_back(Script::Return(Ok(())));
    script_stuck_relogin_failure(&mut client);
    script_stuck_relogin_failure(&mut client);
    script_stuck_relogin_failure(&mut client);
    let mut config = config();
    config.daemon.failure_threshold = 3;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    let (shutdown, daemon) = shutdown_pair();
    let daemon = Daemon::new(client, FakeProbes::up(), config, daemon);
    let shared = daemon.shared();

    // Act — three failed re-logins quarantine the modem.
    let status = run_for(daemon, shutdown, 4_500)
        .await
        .expect("the daemon must stay up until the trigger");

    // Assert — the API failures reached the threshold, with no reboot, and the
    // shutdown skipped the logout because the modem is stuck.
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (4, 0, 3, 0));
    assert_eq!(shared.api_failures(), 3);
    assert!(shared.stuck_until().is_some(), "the modem is quarantined");
    let text = capture.text();
    assert!(
        text.contains("the modem API is stuck"),
        "the stuck declaration is logged: {text}"
    );
    assert!(text.contains("failures=3"), "the count: {text}");
    assert!(
        text.contains("the logout is skipped"),
        "the stuck shutdown skips the logout: {text}"
    );
}

#[tokio::test(start_paused = true)]
async fn test_daemon_relogin_success_resets_the_stuck_counter() {
    // Arrange — one failed re-login, then a successful one.
    let (mut client, record) = recording();
    client.login_scripts.push_back(Script::Return(Ok(())));
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::InvalidSession(
            "gone".to_owned(),
        ))));
    client
        .login_scripts
        .push_back(Script::Return(Err(ApiError::Connection(
            "refused".to_owned(),
        ))));
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::InvalidSession(
            "gone".to_owned(),
        ))));
    client.login_scripts.push_back(Script::Return(Ok(())));
    let mut config = config();
    config.daemon.failure_threshold = 3;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    let (shutdown, daemon) = shutdown_pair();
    let daemon = Daemon::new(client, FakeProbes::up(), config, daemon);
    let shared = daemon.shared();

    // Act — two cycles need a re-login; the second one succeeds.
    let status = run_for(daemon, shutdown, 1_500)
        .await
        .expect("the daemon must stay up until the trigger");

    // Assert — the success cleared the count and avoided the quarantine.
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (3, 1, 2, 0));
    assert_eq!(shared.api_failures(), 0);
    assert_eq!(shared.stuck_until(), None);
}

#[tokio::test(start_paused = true)]
async fn test_daemon_unreachable_relogin_does_not_quarantine() {
    // Arrange — a successful startup login, then two cycles whose re-login
    // answers with a lockout. A lockout is not a transport class, so it must
    // not feed the stuck counter even at a threshold of one.
    let (capture, _guard) = capture_logs();
    let (mut client, _record) = recording();
    client.login_scripts.push_back(Script::Return(Ok(())));
    script_unreachable_relogin_failure(&mut client);
    script_unreachable_relogin_failure(&mut client);
    let mut config = config();
    config.daemon.failure_threshold = 1;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    let (shutdown, daemon) = shutdown_pair();
    let daemon = Daemon::new(client, FakeProbes::up(), config, daemon);
    let shared = daemon.shared();

    // Act — two lockouts reach the re-login path.
    let status = run_for(daemon, shutdown, 2_500)
        .await
        .expect("the daemon must stay up until the trigger");

    // Assert — the daemon kept running and nothing was quarantined.
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(shared.api_failures(), 0);
    assert_eq!(shared.stuck_until(), None);
    let text = capture.text();
    assert!(
        !text.contains("the modem API is stuck"),
        "a non-transport re-login must not quarantine: {text}"
    );
}

#[tokio::test(start_paused = true)]
async fn test_daemon_shutdown_while_stuck_skips_logout() {
    // Arrange — a modem that is already quarantined when the daemon starts.
    let (capture, _guard) = capture_logs();
    let (client, record) = recording();
    let (shutdown, daemon) = shutdown_pair();
    let daemon = Daemon::new(client, FakeProbes::up(), config(), daemon);
    daemon.shared().mark_stuck(Duration::from_secs(3_600), 3);

    // Act — the trigger fires during the cooldown.
    let status = run_for(daemon, shutdown, 100)
        .await
        .expect("the shutdown trigger must fire");

    // Assert — the daemon did not open a session to the stuck modem.
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (1, 0, 0, 0));
    let text = capture.text();
    assert!(
        text.contains("the logout is skipped"),
        "the skipped logout is logged: {text}"
    );
}

#[tokio::test(start_paused = true)]
async fn test_daemon_shutdown_during_relogin_exits_cleanly() {
    // Arrange — the WAN call needs a re-login, and the re-login never returns.
    let (mut client, record) = recording();
    client.login_scripts.push_back(Script::Return(Ok(())));
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::Authentication(
            "expired".to_owned(),
        ))));
    client.login_scripts.push_back(Script::Pending);
    let (shutdown, daemon) = shutdown_pair();
    let started = Instant::now();

    // Act — the trigger fires while the re-login is still pending.
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        1_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");
    let elapsed = started.elapsed();

    // Assert — a clean exit at the trigger, not after the API timeout.
    assert_eq!(
        (status, counts(&record)),
        (ExitStatus::Success, (2, 1, 1, 0))
    );
    assert!(
        elapsed <= Duration::from_secs(2),
        "the shutdown must not wait for the re-login: {elapsed:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn test_daemon_wan_transport_error_continues() {
    // Arrange
    let (mut client, record) = recording();
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::Connection(
            "refused".to_owned(),
        ))));
    client.wan_scripts.push_back(Script::Return(Ok(wan_up())));
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        1_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (1, 1, 2, 0));
}

#[tokio::test(start_paused = true)]
async fn daemon_no_overlap() {
    // Arrange
    let (mut client, record) = recording();
    client
        .wan_scripts
        .push_back(Script::Delay(Duration::from_secs(3), Ok(wan_up())));
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        2_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (1, 1, 1, 0));
}

#[tokio::test(start_paused = true)]
async fn daemon_shutdown_within_deadline() {
    // Arrange
    let (mut client, record) = recording();
    client.logout_scripts.push_back(Script::Pending);
    let (shutdown, daemon) = shutdown_pair();
    let started = Instant::now();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        100,
    )
    .await
    .expect("the shutdown trigger must fire");
    let elapsed = started.elapsed();

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert!(
        elapsed >= LOGOUT_TIMEOUT,
        "the logout cap must fire: {elapsed:?}"
    );
    assert!(
        elapsed <= SHUTDOWN_DEADLINE,
        "the shutdown deadline must hold: {elapsed:?}"
    );
    assert_eq!(counts(&record), (1, 1, 1, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_logout_failure_still_exits_zero() {
    // Arrange
    let (mut client, record) = recording();
    client
        .logout_scripts
        .push_back(Script::Return(Err(ApiError::Connection(
            "refused".to_owned(),
        ))));
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        100,
    )
    .await
    .expect("the shutdown trigger must fire");

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(counts(&record), (1, 1, 1, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_second_signal_exits_without_waiting() {
    // Arrange
    let (mut client, record) = recording();
    client.logout_scripts.push_back(Script::Pending);
    let (shutdown, daemon) = shutdown_pair();
    let started = Instant::now();

    // Act
    let run = Daemon::new(client, FakeProbes::up(), config(), daemon).run();
    let driver = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        shutdown
            .send(true)
            .expect("the daemon receives the first trigger");
        tokio::time::sleep(Duration::from_millis(100)).await;
        shutdown
            .send(true)
            .expect("the daemon waits for the second trigger");
    };
    let (status, ()) = tokio::join!(run, driver);
    let elapsed = started.elapsed();

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert!(
        elapsed < LOGOUT_TIMEOUT,
        "the second trigger must skip the logout wait: {elapsed:?}"
    );
    assert_eq!(counts(&record), (1, 1, 1, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_interval_below_floor_logs_warning() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let (client, _record) = recording();
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        100,
    )
    .await
    .expect("the shutdown trigger must fire");

    // Assert
    assert_eq!(status, ExitStatus::Success);
    let text = capture.text();
    assert!(
        text.contains("shorter than"),
        "the short interval must warn: {text}"
    );
}

#[tokio::test(start_paused = true)]
async fn test_daemon_interval_at_floor_logs_no_warning() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let (client, _record) = recording();
    let mut config = config();
    config.daemon.interval_secs = 60;
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config, daemon),
        shutdown,
        100,
    )
    .await
    .expect("the shutdown trigger must fire");

    // Assert
    assert_eq!(status, ExitStatus::Success);
    let text = capture.text();
    assert!(
        !text.contains("shorter than"),
        "a normal interval must not warn: {text}"
    );
}

#[test]
fn test_daemon_tick_interval_zero_uses_one_second() {
    // Arrange
    let mut config = config();
    config.daemon.interval_secs = 0;

    // Act
    let interval = interval_from(&config);

    // Assert
    assert_eq!(interval, Duration::from_secs(1));
}

#[test]
fn test_daemon_tick_interval_negative_uses_one_second() {
    // Arrange
    let mut config = config();
    config.daemon.interval_secs = -5;

    // Act
    let interval = interval_from(&config);

    // Assert
    assert_eq!(interval, Duration::from_secs(1));
}

#[test]
fn test_daemon_client_config_maps_min_request_interval() {
    // Arrange
    let mut config = config();
    config.connection.min_request_interval_ms = 750;

    // Act
    let settings = client_config(&config, "unused"); // gitleaks:allow - test-only fake credential

    // Assert
    assert_eq!(settings.min_request_interval, Duration::from_millis(750));
}

#[test]
fn test_daemon_client_config_maps_zero_min_request_interval() {
    // Arrange
    let mut config = config();
    config.connection.min_request_interval_ms = 0;

    // Act
    let settings = client_config(&config, "unused"); // gitleaks:allow - test-only fake credential

    // Assert — zero disables the API-wide limiter.
    assert_eq!(settings.min_request_interval, Duration::ZERO);
}

#[test]
fn test_daemon_client_config_maps_the_protocol() {
    // Arrange
    let mut config = config();
    config.modem.protocol = sagemcom_config::Protocol::Rest;

    // Act
    let settings = client_config(&config, "unused"); // gitleaks:allow - test-only fake credential

    // Assert
    assert_eq!(settings.api_mode, sagemcom_api::ApiMode::Rest);
}

#[test]
fn test_daemon_build_transport_applies_the_configured_timeout() -> Result<(), Box<dyn Error>> {
    // Arrange
    let mut config = config();
    config.connection.timeout_secs = 42.0;

    // Act
    let transport = build_transport(&config)?;

    // Assert — the configured timeout reaches the transport settings.
    assert_eq!(transport.timeout(), Duration::from_secs(42));
    Ok(())
}

#[test]
fn test_daemon_build_transport_keeps_verification_by_default() -> Result<(), Box<dyn Error>> {
    // Arrange
    let config = config();

    // Act
    let transport = build_transport(&config)?;

    // Assert
    assert!(!transport.accepts_invalid_certs());
    Ok(())
}

#[test]
fn test_daemon_build_transport_disables_verification_when_configured() -> Result<(), Box<dyn Error>>
{
    // Arrange
    let mut config = config();
    config.connection.verify_tls = false;

    // Act
    let transport = build_transport(&config)?;

    // Assert
    assert!(transport.accepts_invalid_certs());
    Ok(())
}

#[test]
fn test_daemon_build_transport_rejects_a_missing_ca_certificate() {
    // Arrange — a path that holds no certificate.
    let mut config = config();
    config.connection.ca_cert = "/nonexistent/sagemcom-test-ca.pem".to_owned();

    // Act
    let result = build_transport(&config);

    // Assert
    assert!(matches!(result, Err(TransportBuildError::Transport { .. })));
}

#[test]
fn test_daemon_build_transport_rejects_an_unrepresentable_timeout() {
    // Arrange — an infinite timeout that no duration can represent.
    let mut config = config();
    config.connection.timeout_secs = f64::INFINITY;

    // Act
    let result = build_transport(&config);

    // Assert
    assert!(matches!(result, Err(TransportBuildError::Timeout { .. })));
}

#[test]
fn test_daemon_login_never_logs_password() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let password = "hunter2-correct-horse-battery"; // gitleaks:allow - test-only fake credential
    let settings = client_config(&config(), password);

    // Act
    log_startup(&settings, &config(), Duration::from_secs(60), None);

    // Assert
    let text = capture.text();
    assert!(
        text.contains("192.168.1.1"),
        "the startup log must be captured: {text}"
    );
    assert!(
        !text.contains(password),
        "the startup log must not hold the password: {text}"
    );
    assert!(
        !format!("{settings:?}").contains(password),
        "the client settings must redact the password"
    );
}

#[test]
fn test_daemon_startup_logs_operational_fields() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let settings = client_config(&config(), "unused"); // gitleaks:allow - test-only fake credential
    let log_file = Path::new("/tmp/sagemcom-daemon.log");

    // Act
    log_startup(
        &settings,
        &config(),
        Duration::from_secs(60),
        Some(log_file),
    );

    // Assert — the operator sees the reboot limits and the two paths.
    let text = capture.text();
    assert!(
        text.contains("failure_threshold="),
        "the startup log must name the failure threshold: {text}"
    );
    assert!(
        text.contains("reboot_cooldown_secs="),
        "the startup log must name the cooldown: {text}"
    );
    assert!(
        text.contains("max_reboots_per_run="),
        "the startup log must name the reboot cap: {text}"
    );
    assert!(
        text.contains("scheduled_reboot_secs="),
        "the startup log must name the scheduled interval: {text}"
    );
    assert!(
        text.contains("log_file=/tmp/sagemcom-daemon.log"),
        "the startup log must name the log file: {text}"
    );
    assert!(
        text.contains("socket_path="),
        "the startup log must name the socket path: {text}"
    );
}

#[test]
fn test_daemon_startup_logs_the_resolved_log_file() {
    // Arrange — the log file comes from `[logging] file`.
    let (capture, _guard) = capture_logs();
    let mut config = config();
    config.logging.file = "/tmp/from-config.log".to_owned();
    let settings = client_config(&config, "unused"); // gitleaks:allow - test-only fake credential

    // Act
    let log_file = resolve_log_file(&config, &no_env);
    log_startup(
        &settings,
        &config,
        Duration::from_secs(60),
        log_file.as_deref(),
    );

    // Assert — the summary names the resolved file, not `none`.
    let text = capture.text();
    assert!(
        text.contains("log_file=/tmp/from-config.log"),
        "the startup log must name the resolved log file: {text}"
    );
}

#[tokio::test(start_paused = true)]
async fn test_daemon_shutdown_logs_uptime() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let (client, _record) = recording();
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        100,
    )
    .await
    .expect("the shutdown trigger must fire");

    // Assert — one shutdown line carries a reason and the uptime.
    assert_eq!(status, ExitStatus::Success);
    let text = capture.text();
    assert!(
        text.contains("stopping the daemon"),
        "the shutdown must be logged: {text}"
    );
    assert!(
        text.contains("reason=shutdown"),
        "the shutdown log must name the reason: {text}"
    );
    assert!(
        text.contains("uptime_secs="),
        "the shutdown log must carry the uptime: {text}"
    );
}

#[test]
fn test_daemon_shutdown_reason_maps_each_status() {
    // Arrange and act — one call per exit status.
    let reasons = (
        shutdown_reason(ExitStatus::Success),
        shutdown_reason(ExitStatus::Failure),
        shutdown_reason(ExitStatus::Usage),
        shutdown_reason(ExitStatus::Authentication),
        shutdown_reason(ExitStatus::Network),
        shutdown_reason(ExitStatus::Config),
    );

    // Assert — each status maps to its documented reason.
    assert_eq!(
        reasons,
        (
            "shutdown",
            "failure",
            "usage",
            "relogin_limit",
            "network",
            "config"
        )
    );
}

#[tokio::test]
async fn test_daemon_relogin_logs_succeeded() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let (client, _record) = recording();
    let (shutdown, _receiver) = watch::channel(false);
    let shared = Daemon::new(client, FakeProbes::up(), config(), shutdown).shared();
    let mut failures = 2;

    // Act
    let outcome = relogin(&shared, &mut failures).await;

    // Assert — a successful re-login reports `LoggedIn`, resets the counter
    // and is logged.
    assert_eq!(outcome, ReloginOutcome::LoggedIn);
    assert_eq!(failures, 0);
    let text = capture.text();
    assert!(
        text.contains("the re-login succeeded"),
        "the re-login must be logged: {text}"
    );
}

#[tokio::test(start_paused = true)]
async fn test_daemon_relogin_logs_requested_and_succeeded() {
    // Arrange — the first WAN call sees an expired session, the next is healthy.
    let (capture, _guard) = capture_logs();
    let (mut client, _record) = recording();
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::Authentication(
            "expired".to_owned(),
        ))));
    client.wan_scripts.push_back(Script::Return(Ok(wan_up())));
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), daemon),
        shutdown,
        1_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — the loop logs the request and the successful re-login.
    assert_eq!(status, ExitStatus::Success);
    let text = capture.text();
    assert!(
        text.contains("a re-login was requested"),
        "the request must be logged: {text}"
    );
    assert!(
        text.contains("the re-login succeeded"),
        "the success must be logged: {text}"
    );
}

/// Return no environment value.
fn no_env(_key: &str) -> Option<String> {
    None
}

/// Build the startup arguments for one configuration file.
fn startup_cli(config: &Path) -> Cli {
    Cli::try_parse_from([
        "sagemcom-daemon",
        "--config",
        config.to_str().expect("the temporary path is UTF-8"),
    ])
    .expect("the startup arguments parse")
}

/// Build a valid configuration that names a socket in the temporary directory.
fn valid_config(dir: &Path) -> Config {
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
        .expect("make the temporary directory private");
    let mut config = Config::default();
    config.modem.host = "192.168.1.1".to_owned();
    config.modem.user = "admin".to_owned();
    config.modem.password = HiddenString::from("hunter2");
    config.control.socket_path = dir.join("daemon.sock").to_string_lossy().into_owned();
    config
}

/// Write one configuration with mode 0600 and return its path.
fn write_config(dir: &Path, config: &Config) -> Result<PathBuf, io::Error> {
    let path = dir.join("config.toml");
    fs::write(&path, template::render(config))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

/// Return the fixture bundle identity of the startup matrix.
fn grant_bundle() -> BundleIdentity {
    BundleIdentity {
        id: BUNDLE_ID.to_owned(),
        path: PathBuf::from("/opt/sagemcom/libexec/sagemcom/sagemcom-daemon.app"),
    }
}

/// Return one v1 grant record for a bundle path.
fn grant_record(path: &Path, epoch_secs: i64) -> Vec<u8> {
    format!("v1 {epoch_secs} {BUNDLE_ID} {}\n", path.display()).into_bytes()
}

/// Build one prepared startup input.
fn prepared_with(platform: Platform) -> Prepared {
    let mut config = config();
    config.modem.user = "admin".to_owned();
    config.modem.password = HiddenString::from("hunter2");
    config.control.socket_path = "/tmp/sagemcom-test/daemon.sock".to_owned();
    Prepared {
        path: PathBuf::new(),
        config,
        password: SecretString::from("hunter2"),
        platform,
    }
}

/// Run the startup checks and capture the standard error text.
#[expect(
    clippy::too_many_arguments,
    reason = "the test helper mirrors the four startup inputs"
)]
fn startup(
    prepared: &Prepared,
    bundle: Option<&BundleIdentity>,
    record: Option<&[u8]>,
    reachable: bool,
) -> Result<(StartupVerdict, String), Box<dyn Error>> {
    let mut stderr = Vec::new();
    let inputs = StartupInputs {
        bundle,
        record,
        reachable,
    };
    let verdict = startup_checks(prepared, &inputs, &mut stderr)?;
    Ok((verdict, String::from_utf8(stderr)?))
}

#[test]
fn test_daemon_startup_empty_host_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.host = String::new();
    let path = write_config(dir.path(), &config)?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Config);
    assert!(stderr.contains("modem.host"), "stderr: {stderr}");
    assert!(
        stderr.contains("sagemcom config set modem.host"),
        "stderr: {stderr}"
    );
    Ok(())
}

#[test]
fn test_daemon_startup_empty_user_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.user = String::new();
    let path = write_config(dir.path(), &config)?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Config);
    assert!(stderr.contains("modem.user"), "stderr: {stderr}");
    assert!(
        stderr.contains("sagemcom config set modem.user"),
        "stderr: {stderr}"
    );
    Ok(())
}

#[test]
fn test_daemon_startup_empty_password_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.password = HiddenString::from("");
    let path = write_config(dir.path(), &config)?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Config);
    assert!(stderr.contains("modem.password"), "stderr: {stderr}");
    assert!(
        stderr.contains("sagemcom config set modem.password --stdin"),
        "stderr: {stderr}"
    );
    Ok(())
}

#[test]
fn test_daemon_startup_linux_grant_is_not_required() -> Result<(), Box<dyn Error>> {
    // Arrange
    let (capture, _guard) = capture_logs();
    let prepared = prepared_with(Platform::Linux);

    // Act
    let (verdict, stderr) = startup(&prepared, None, None, true)?;

    // Assert
    assert_eq!(verdict, StartupVerdict::Continue);
    assert_eq!(stderr, "");
    let text = capture.text();
    assert!(text.contains("not required"), "log: {text}");
    Ok(())
}

#[test]
fn test_daemon_startup_gate_disabled_is_not_required() -> Result<(), Box<dyn Error>> {
    // Arrange
    let (capture, _guard) = capture_logs();
    let mut prepared = prepared_with(Platform::MacOs);
    prepared.config.daemon.require_local_network_grant = false;

    // Act
    let (verdict, _stderr) = startup(&prepared, None, None, true)?;

    // Assert
    assert_eq!(verdict, StartupVerdict::Continue);
    let text = capture.text();
    assert!(text.contains("not required"), "log: {text}");
    Ok(())
}

#[test]
fn test_daemon_startup_source_build_with_gate_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange — no app bundle and the gate enabled.
    let prepared = prepared_with(Platform::MacOs);

    // Act
    let (verdict, stderr) = startup(&prepared, None, None, true)?;

    // Assert
    assert_eq!(verdict, StartupVerdict::Exit(ExitStatus::Config));
    assert!(
        stderr.contains("no sagemcom-daemon.app bundle"),
        "stderr: {stderr}"
    );
    assert!(
        stderr.contains("daemon.require_local_network_grant = false"),
        "stderr: {stderr}"
    );
    Ok(())
}

#[test]
fn test_daemon_startup_absent_record_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let prepared = prepared_with(Platform::MacOs);
    let bundle = grant_bundle();

    // Act
    let (verdict, stderr) = startup(&prepared, Some(&bundle), None, true)?;

    // Assert
    assert_eq!(verdict, StartupVerdict::Exit(ExitStatus::Config));
    assert!(
        stderr.contains("no local network grant record"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("local-network-grant"), "stderr: {stderr}");
    assert!(
        stderr.contains("sagemcom-daemon authorize"),
        "stderr: {stderr}"
    );
    assert!(
        stderr.contains("proves that the permission step ran on this machine"),
        "stderr: {stderr}"
    );
    Ok(())
}

#[test]
fn test_daemon_startup_malformed_record_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let prepared = prepared_with(Platform::MacOs);
    let bundle = grant_bundle();

    // Act
    let (verdict, stderr) = startup(&prepared, Some(&bundle), Some(b"not a record\n"), true)?;

    // Assert
    assert_eq!(verdict, StartupVerdict::Exit(ExitStatus::Config));
    assert!(stderr.contains("is malformed"), "stderr: {stderr}");
    assert!(stderr.contains("local-network-grant"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_foreign_record_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange — a record that another bundle identifier earned.
    let prepared = prepared_with(Platform::MacOs);
    let bundle = grant_bundle();
    let record = format!("v1 1 com.example.other {}\n", bundle.path.display());

    // Act
    let (verdict, stderr) = startup(&prepared, Some(&bundle), Some(record.as_bytes()), true)?;

    // Assert
    assert_eq!(verdict, StartupVerdict::Exit(ExitStatus::Config));
    assert!(
        stderr.contains("issued for bundle `com.example.other`"),
        "stderr: {stderr}"
    );
    assert!(
        stderr.contains(BUNDLE_ID),
        "the message names the expected bundle: {stderr}"
    );
    Ok(())
}

#[test]
fn test_daemon_startup_moved_record_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange — a record that names another bundle path.
    let prepared = prepared_with(Platform::MacOs);
    let bundle = grant_bundle();
    let record = format!("v1 1 {BUNDLE_ID} /old/sagemcom-daemon.app\n");

    // Act
    let (verdict, stderr) = startup(&prepared, Some(&bundle), Some(record.as_bytes()), true)?;

    // Assert
    assert_eq!(verdict, StartupVerdict::Exit(ExitStatus::Config));
    assert!(
        stderr.contains("names bundle path /old/sagemcom-daemon.app"),
        "stderr: {stderr}"
    );
    let running = bundle.path.display().to_string();
    assert!(stderr.contains(&running), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_matching_record_is_allowed() -> Result<(), Box<dyn Error>> {
    // Arrange
    let prepared = prepared_with(Platform::MacOs);
    let bundle = grant_bundle();
    let record = grant_record(&bundle.path, 1);

    // Act
    let (verdict, stderr) = startup(&prepared, Some(&bundle), Some(&record), true)?;

    // Assert
    assert_eq!(verdict, StartupVerdict::Continue);
    assert_eq!(stderr, "");
    Ok(())
}

#[test]
fn test_daemon_startup_stale_record_is_allowed() -> Result<(), Box<dyn Error>> {
    // Arrange — the daemon ignores the authorize freshness window.
    let prepared = prepared_with(Platform::MacOs);
    let bundle = grant_bundle();
    let record = grant_record(&bundle.path, 0);

    // Act
    let (verdict, _stderr) = startup(&prepared, Some(&bundle), Some(&record), true)?;

    // Assert
    assert_eq!(verdict, StartupVerdict::Continue);
    Ok(())
}

#[test]
fn test_daemon_startup_powered_off_modem_warns_and_continues() -> Result<(), Box<dyn Error>> {
    // Arrange — a matching record, but the modem does not answer the probe.
    let (capture, _guard) = capture_logs();
    let prepared = prepared_with(Platform::MacOs);
    let bundle = grant_bundle();
    let record = grant_record(&bundle.path, 1);

    // Act
    let (verdict, stderr) = startup(&prepared, Some(&bundle), Some(&record), false)?;

    // Assert — startup continues and the warning names the address and causes.
    assert_eq!(verdict, StartupVerdict::Continue);
    assert_eq!(stderr, "");
    let text = capture.text();
    assert!(text.contains("WARN"), "log: {text}");
    assert!(
        text.contains("host_port=192.168.1.1:80"),
        "the warning names host:port: {text}"
    );
    assert!(text.contains("may be off"), "log: {text}");
    assert!(text.contains("unreachable"), "log: {text}");
    assert!(text.contains("Local Network permission"), "log: {text}");
    Ok(())
}

#[test]
fn test_daemon_startup_reachable_modem_logs_no_warning() -> Result<(), Box<dyn Error>> {
    // Arrange
    let (capture, _guard) = capture_logs();
    let prepared = prepared_with(Platform::MacOs);
    let bundle = grant_bundle();
    let record = grant_record(&bundle.path, 1);

    // Act
    let (verdict, _stderr) = startup(&prepared, Some(&bundle), Some(&record), true)?;

    // Assert
    assert_eq!(verdict, StartupVerdict::Continue);
    let text = capture.text();
    assert!(!text.contains("WARN"), "log: {text}");
    Ok(())
}

#[test]
fn test_daemon_startup_probe_warning_is_a_constant_path() {
    // Arrange — the probe result is a boolean, so the warning cannot stop the
    // daemon. This test pins the pure logging helper.
    let (capture, _guard) = capture_logs();

    // Act
    log_startup_probe(&config(), false);

    // Assert
    let text = capture.text();
    assert!(text.contains("did not answer at startup"), "log: {text}");
}

#[test]
fn test_daemon_startup_grant_status_is_not_consumed() {
    // Arrange — the allowed status is an inert value, not an error.
    let prepared = prepared_with(Platform::MacOs);
    let bundle = grant_bundle();
    let record = grant_record(&bundle.path, 1);

    // Act
    let status = sagemcom_config::grant::evaluate(
        &prepared.config,
        Platform::MacOs,
        Some(&bundle),
        Some(&record),
    );

    // Assert
    assert_eq!(status, Ok(GrantStatus::Allowed));
}

/// Run the startup prelude and capture the standard error text.
fn prepare_with(
    cli: &Cli,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<(PreparedOutcome, String), Box<dyn Error>> {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let outcome = {
        let mut context = RunContext {
            env,
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        prepare(cli, &mut context)?
    };
    Ok((outcome, String::from_utf8(stderr)?))
}

#[test]
fn test_daemon_startup_unresolvable_config_path_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let cli = Cli::try_parse_from(["sagemcom-daemon"])?;

    // Act
    let (outcome, stderr) = prepare_with(&cli, &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Config);
    assert!(stderr.contains("--config"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_invalid_port_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.port = 0;
    let path = write_config(dir.path(), &config)?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Config);
    assert!(stderr.contains("modem.port"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_missing_config_file_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("absent.toml");

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Config);
    assert!(stderr.contains("does not exist"), "stderr: {stderr}");
    assert!(
        stderr.contains("sagemcom config set modem.host"),
        "stderr: {stderr}"
    );
    Ok(())
}

#[test]
fn test_daemon_startup_unreadable_config_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(dir.path()), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Config);
    assert!(stderr.contains("is not a regular file"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_unknown_key_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let body = format!("{}bogus = 1\n", template::render(&valid_config(dir.path())));
    let path = dir.path().join("config.toml");
    fs::write(&path, body)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Config);
    assert!(stderr.contains("logging.bogus"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_loose_config_exits_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_config(dir.path()))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Config, "stderr: {stderr}");
    assert!(stderr.contains("chmod 600"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_valid_inputs_prepare_ready() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_config(dir.path()))?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Ready(prepared) = outcome else {
        panic!("the prelude must be ready");
    };
    assert_eq!(prepared.config.modem.host, "192.168.1.1");
    assert_eq!(prepared.password.expose_secret(), "hunter2");
    assert_eq!(stderr, "");
    Ok(())
}

/// Run the daemon entry point and capture the standard error text.
async fn run_with(
    cli: &Cli,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<(ExitStatus, String), Box<dyn Error>> {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let status = {
        let mut context = RunContext {
            env,
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        super::run(cli, &mut context).await?
    };
    Ok((status, String::from_utf8(stderr)?))
}

#[tokio::test]
async fn test_daemon_refuses_agent_context() -> Result<(), Box<dyn Error>> {
    // Arrange — an agent context without the deliberate override.
    let cli = Cli::try_parse_from(["sagemcom-daemon"])?;
    let env = |name: &str| (name == "AGENT").then(|| "1".to_owned());

    // Act
    let (status, stderr) = run_with(&cli, &env).await?;

    // Assert — the refusal names both variables and stops before the config.
    assert_eq!(status, ExitStatus::Failure);
    assert!(stderr.contains("AGENT=1"), "stderr: {stderr}");
    assert!(
        stderr.contains("SAGEMCOM_ALLOW_AGENT=1"),
        "stderr: {stderr}"
    );
    Ok(())
}

#[tokio::test]
async fn test_daemon_allows_agent_with_allow_variable() -> Result<(), Box<dyn Error>> {
    // Arrange — the operator sets the deliberate override.
    let cli = Cli::try_parse_from(["sagemcom-daemon"])?;
    let env = |name: &str| match name {
        "AGENT" | "SAGEMCOM_ALLOW_AGENT" => Some("1".to_owned()),
        _ => None,
    };

    // Act
    let (status, stderr) = run_with(&cli, &env).await?;

    // Assert — startup continues to the config path, which is unresolved.
    assert_eq!(status, ExitStatus::Config);
    assert!(stderr.contains("--config"), "stderr: {stderr}");
    Ok(())
}

/// Build one fake probe set and the handle that reads its counters.
fn fake_probes() -> (FakeProbes, Arc<Mutex<ProbeRecord>>) {
    let record = Arc::new(Mutex::new(ProbeRecord::default()));
    let probes = FakeProbes {
        record: Arc::clone(&record),
        ..FakeProbes::up()
    };
    (probes, record)
}

/// Build one shared runtime from a recording client and a fake probe set.
fn shared_with(client: RecordingClient, probes: FakeProbes, config: Config) -> Shared {
    let (shutdown, _receiver) = watch::channel(false);
    Shared::new(
        Box::new(client),
        Box::new(probes),
        config,
        PathBuf::new(),
        shutdown,
    )
}

#[tokio::test]
async fn daemon_site_client_build_error_counts_nothing() {
    // Arrange — a probe client build failure is not a remote fault.
    let (client, _client_record) = recording();
    let (mut probes, _probe_record) = fake_probes();
    probes.sites = Err(ProbeError::Client {
        message: "cannot build the probe client".to_owned(),
    });
    let shared = shared_with(client, probes, config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the cycle publishes a failed report and counts nothing.
    assert!(!run.relogin);
    assert_eq!(shared.status_snapshot().consecutive_failures, 0);
    assert!(run.report.is_some_and(|report| !report.ok));
}

#[tokio::test]
async fn daemon_unknown_wan_runs_the_site_step() {
    // Arrange — an unsupported WAN status leaves the decision to the sites.
    let (mut client, _client_record) = recording();
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::NotSupportedInRest(
            "wan status".to_owned(),
        ))));
    let (probes, probe_record) = fake_probes();
    let shared = shared_with(client, probes, config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — one modem and one site call, and a passing site keeps the cycle clean.
    let report = run.report.expect("a completed cycle publishes a report");
    assert_eq!(probe_counts(&probe_record), (1, 1, 1));
    assert_eq!(shared.status_snapshot().consecutive_failures, 0);
    assert!(report.ok);
    assert_eq!(report.steps.wan, StepState::Unknown);
}

#[tokio::test]
async fn daemon_unknown_path_runs_the_site_step() {
    // Arrange — a firmware without the WAN path still runs the site step.
    let (mut client, _client_record) = recording();
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::UnknownPath(
            "Wan/Status".to_owned(),
        ))));
    let (probes, probe_record) = fake_probes();
    let shared = shared_with(client, probes, config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the unknown WAN counts nothing and the site result decides.
    let report = run.report.expect("a completed cycle publishes a report");
    assert_eq!(probe_counts(&probe_record), (1, 1, 1));
    assert_eq!(shared.status_snapshot().consecutive_failures, 0);
    assert!(report.ok);
    assert_eq!(report.steps.wan, StepState::Unknown);
}

#[tokio::test]
async fn daemon_site_failure_counts_one_failure() {
    // Arrange — link, modem and WAN are up, and every site fails.
    let (client, _client_record) = recording();
    let (mut probes, _probe_record) = fake_probes();
    probes.sites = Ok(false);
    let shared = shared_with(client, probes, config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the ladder failure counts exactly one failure.
    let report = run.report.expect("a completed cycle publishes a report");
    assert_eq!(shared.status_snapshot().consecutive_failures, 1);
    assert!(!report.ok);
    assert_eq!(report.steps.sites, StepState::Failed);
}

#[tokio::test]
async fn test_daemon_relogin_at_threshold_one_counts_nothing() {
    // Arrange — a threshold of one and an expired session on the WAN call.
    let (mut client, record) = recording();
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::Authentication(
            "expired".to_owned(),
        ))));
    let (probes, _probe_record) = fake_probes();
    let mut cfg = config();
    cfg.daemon.failure_threshold = 1;
    let shared = shared_with(client, probes, cfg);

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — a re-login is not a failure, so nothing counts and no reboot fires.
    assert!(run.relogin);
    assert!(run.report.is_none());
    assert_eq!(
        (
            shared.status_snapshot().consecutive_failures,
            counts(&record).3
        ),
        (0, 0)
    );
}

#[tokio::test]
async fn daemon_link_down_changes_nothing() {
    // Arrange — a down link.
    let (client, client_record) = recording();
    let (mut probes, probe_record) = fake_probes();
    probes.link = Ok(LinkStatus::Down);
    let shared = shared_with(client, probes, config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — no modem, WAN or site call, and no counter moves.
    let report = run.report.expect("a skipped cycle publishes a report");
    assert_eq!(
        (counts(&client_record), probe_counts(&probe_record)),
        ((0, 0, 0, 0), (1, 0, 0))
    );
    assert_eq!(shared.status_snapshot().consecutive_failures, 0);
    assert!(!report.ok);
    assert_eq!(report.steps.link, StepState::Down);
}

#[tokio::test]
async fn daemon_link_probe_error_counts_nothing() {
    // Arrange — interface enumeration fails, which is not a remote fault.
    let (client, _client_record) = recording();
    let (mut probes, _probe_record) = fake_probes();
    probes.link = Err(ProbeError::Enumeration {
        message: "cannot list the interfaces".to_owned(),
    });
    let shared = shared_with(client, probes, config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the cycle publishes a skipped report and holds the counter.
    assert!(!run.relogin);
    assert!(run.report.is_some_and(|report| !report.ok));
    assert_eq!(shared.status_snapshot().consecutive_failures, 0);
}

#[tokio::test]
async fn daemon_modem_down_short_circuits() {
    // Arrange — the modem probe fails below the default threshold.
    let (client, client_record) = recording();
    let (mut probes, probe_record) = fake_probes();
    probes.modem = false;
    let shared = shared_with(client, probes, config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — no WAN and no site call; the cycle counts exactly one failure.
    let report = run.report.expect("a failed cycle publishes a report");
    assert_eq!(
        (counts(&client_record), probe_counts(&probe_record)),
        ((0, 0, 0, 0), (1, 1, 0))
    );
    assert_eq!(shared.status_snapshot().consecutive_failures, 1);
    assert!(!report.ok);
    assert_eq!(report.steps.modem, StepState::Failed);
}

#[tokio::test]
async fn daemon_reboot_after_threshold() {
    // Arrange — two failures reach a threshold of two.
    let now = Instant::now();
    let (client, record) = recording();
    let (probes, _probe_record) = fake_probes();
    let mut cfg = config();
    cfg.daemon.failure_threshold = 2;
    let shared = shared_with(client, probes, cfg.clone());
    let policy_config = policy_config(&cfg);
    {
        let mut policy = shared.policy();
        policy.record_failure(now);
        policy.record_failure(now);
    }
    let decision = {
        let policy = shared.policy();
        decide(now, &policy, &policy_config)
    };

    // Act
    shared.maybe_reboot(decision, now, &policy_config).await;

    // Assert — one call, the counter resets and the cooldown starts.
    let policy = shared.policy();
    assert_eq!(
        (
            counts(&record).3,
            policy.consecutive_failures(),
            policy.is_cooling(now)
        ),
        (1, 0, true)
    );
}

#[tokio::test(start_paused = true)]
async fn daemon_no_reboot_on_link_down() {
    // Arrange — a down link with a threshold of one.
    let (client, record) = recording();
    let (mut probes, probe_record) = fake_probes();
    probes.link = Ok(LinkStatus::Down);
    let mut cfg = config();
    cfg.daemon.failure_threshold = 1;
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(Daemon::new(client, probes, cfg, daemon), shutdown, 3_500)
        .await
        .expect("the daemon must stay up until the trigger");
    let reboots = counts(&record).3;

    // Assert — four skipped cycles make no reboot and no modem call.
    assert_eq!(
        (status, reboots, probe_counts(&probe_record)),
        (ExitStatus::Success, 0, (4, 0, 0))
    );
}

#[tokio::test(start_paused = true)]
async fn daemon_cooldown() {
    // Arrange — every modem probe fails during one long cooldown.
    let (client, record) = recording();
    let (mut probes, _probe_record) = fake_probes();
    probes.modem = false;
    let mut cfg = config();
    cfg.daemon.failure_threshold = 1;
    cfg.daemon.reboot_cooldown_secs = 1_800;
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(Daemon::new(client, probes, cfg, daemon), shutdown, 5_500)
        .await
        .expect("the daemon must stay up until the trigger");
    let reboots = counts(&record).3;

    // Assert — the second burst is suppressed inside the cooldown.
    assert_eq!((status, reboots), (ExitStatus::Success, 1));
}

#[tokio::test]
async fn daemon_cooldown_skips_without_a_call() {
    // Arrange
    let now = Instant::now();
    let (client, record) = recording();
    let (probes, _probe_record) = fake_probes();
    let cfg = config();
    let shared = shared_with(client, probes, cfg.clone());
    let policy_config = policy_config(&cfg);

    // Act
    shared
        .maybe_reboot(Decision::SkipCooldown, now, &policy_config)
        .await;

    // Assert
    assert_eq!(counts(&record).3, 0);
}

#[tokio::test(start_paused = true)]
async fn daemon_cap() {
    // Arrange — a zero cooldown lets each cycle reach the policy again.
    let (client, record) = recording();
    let (mut probes, probe_record) = fake_probes();
    probes.modem = false;
    let mut cfg = config();
    cfg.daemon.failure_threshold = 1;
    cfg.daemon.reboot_cooldown_secs = 0;
    cfg.daemon.max_reboots_per_run = 12;
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(Daemon::new(client, probes, cfg, daemon), shutdown, 14_500)
        .await
        .expect("the daemon must stay up until the trigger");
    let reboots = counts(&record).3;

    // Assert — fifteen failures make twelve reboots; the rest are refused.
    assert_eq!(
        (status, reboots, probe_counts(&probe_record).1),
        (ExitStatus::Success, 12, 15)
    );
}

#[tokio::test]
async fn test_actuator_reboot_failure_is_not_retried() {
    // Arrange — the one reboot call fails.
    let now = Instant::now();
    let (mut client, record) = recording();
    client
        .reboot_scripts
        .push_back(Script::Return(Err(ApiError::Connection(
            "refused".to_owned(),
        ))));
    let (probes, _probe_record) = fake_probes();
    let mut cfg = config();
    cfg.daemon.failure_threshold = 1;
    let shared = shared_with(client, probes, cfg.clone());
    let policy_config = policy_config(&cfg);
    {
        let mut policy = shared.policy();
        policy.record_failure(now);
    }

    // Act
    shared
        .maybe_reboot(Decision::Reboot, now, &policy_config)
        .await;

    // Assert — one attempt and no retry; the attempt is recorded before the
    // call, so the counter resets and the cooldown starts even on failure.
    let policy = shared.policy();
    assert_eq!(
        (
            counts(&record).3,
            policy.consecutive_failures(),
            policy.is_cooling(now)
        ),
        (1, 0, true)
    );
}

#[tokio::test]
async fn test_actuator_reboot_failure_starts_cooldown() {
    // Arrange — a threshold of one and a reboot call that fails.
    let now = Instant::now();
    let (mut client, record) = recording();
    client
        .reboot_scripts
        .push_back(Script::Return(Err(ApiError::Connection(
            "refused".to_owned(),
        ))));
    let (probes, _probe_record) = fake_probes();
    let mut cfg = config();
    cfg.daemon.failure_threshold = 1;
    let shared = shared_with(client, probes, cfg.clone());
    let policy_config = policy_config(&cfg);

    // Act — two failing cycles one second apart.
    shared
        .count_failure(now, &policy_config, CycleOrigin::Scheduled)
        .await;
    let later = now + Duration::from_secs(1);
    shared
        .count_failure(later, &policy_config, CycleOrigin::Scheduled)
        .await;

    // Assert — the recorded attempt suppresses the second cycle, so exactly
    // one call was made over the two failures.
    let policy = shared.policy();
    assert_eq!(
        (
            counts(&record).3,
            policy.consecutive_failures(),
            policy.is_cooling(later)
        ),
        (1, 0, true)
    );
}

#[tokio::test]
async fn test_daemon_shutdown_request_sees_an_earlier_true() {
    // Arrange — a shutdown that fired before the receiver subscribed.
    let (sender, mut receiver) = watch::channel(false);
    sender.send(true).expect("the test receiver is still alive");

    // Act — the wait must observe the stored value, not only a later change.
    tokio::time::timeout(Duration::from_millis(10), shutdown_request(&mut receiver))
        .await
        .expect("an earlier true returns at once");
}

#[test]
fn test_daemon_next_deadline_clamps_a_large_interval() {
    // Arrange — a directly built daemon may hold an interval that no instant
    // can represent; validation bounds a loaded file, but this path does not.
    let (client, _record) = recording();
    let (probes, _probe_record) = fake_probes();
    let mut cfg = config();
    cfg.daemon.interval_secs = i64::MAX;
    let shared = shared_with(client, probes, cfg);

    // Act
    let deadline = next_deadline(&shared);

    // Assert — the checked add falls back to the schema's maximum wait.
    assert!(
        deadline.saturating_duration_since(Instant::now()) <= Duration::from_secs(86_401),
        "the fallback deadline must stay bounded"
    );
}

#[tokio::test(start_paused = true)]
async fn daemon_cycle_lock_skips_a_tick() {
    // Arrange — the control plane holds the cycle lock.
    let (client, _record) = recording();
    let (probes, probe_record) = fake_probes();
    let (shutdown, daemon_sender) = shutdown_pair();
    let daemon = Daemon::new(client, probes, config(), daemon_sender);
    let shared = daemon.shared();
    let guard = shared.cycle_lock().lock().await;
    let run = tokio::spawn(daemon.run());

    // Act — let more than one interval elapse while the lock is held.
    tokio::time::sleep(Duration::from_secs(2)).await;

    // Assert — no tick ran a probe.
    assert_eq!(
        probe_counts(&probe_record),
        (0, 0, 0),
        "a held cycle lock must skip the tick"
    );

    // Act — release the lock and let the next tick run.
    drop(guard);
    tokio::time::sleep(Duration::from_secs(2)).await;

    // Assert — exactly the released cycle ran.
    assert!(
        probe_counts(&probe_record).0 >= 1,
        "the next tick must run one cycle"
    );

    // Act — stop the loop.
    shutdown
        .send(true)
        .expect("the daemon receives the trigger");
    assert_eq!(
        run.await.expect("the daemon task joins"),
        ExitStatus::Success
    );
}

#[tokio::test]
async fn test_daemon_control_bind_conflict_exits_usage() -> Result<(), Box<dyn Error>> {
    // Arrange — a live socket at the path that the daemon will bind.
    let dir = TempDir::new()?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
    let path = dir.path().join("control.sock");
    let live = UnixListener::bind(&path)?;
    let (client, record) = recording();
    let (shutdown, _receiver) = watch::channel(false);
    let daemon =
        Daemon::with_config_path(client, FakeProbes::up(), config(), PathBuf::new(), shutdown);
    let mut stderr = Vec::new();

    // Act — the production glue refuses the occupied socket before login.
    let status = run_with_control_plane(daemon, &path, &mut stderr).await?;

    // Assert — exit 2 names the socket, and no login reached the fake.
    assert_eq!(status, ExitStatus::Usage);
    let stderr = String::from_utf8(stderr)?;
    assert!(
        stderr.contains("cannot open the control socket"),
        "stderr: {stderr}"
    );
    assert_eq!(counts(&record), (0, 0, 0, 0));
    drop(live);
    Ok(())
}

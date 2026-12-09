// SPDX-License-Identifier: MIT

use std::collections::VecDeque;
use std::error::Error;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clap::Parser;
use sagemcom_api::{ApiError, BoxFuture, WanStats, WanStatus};
use secrecy::ExposeSecret;
use tempfile::TempDir;
use tokio::sync::watch;
use tokio::time::Instant;
use tracing_subscriber::fmt::MakeWriter;

use super::{
    Cycle, CycleOutcome, Daemon, LOGOUT_TIMEOUT, PreparedOutcome, SHUTDOWN_DEADLINE, StepError,
    client_config, log_startup, prepare, tick_interval, wan_outcome,
};
use crate::cli::{Cli, ExitStatus, RunContext};
use crate::client::ModemClient;
use crate::config::DaemonConfig;
use crate::ladder::WanOutcome;
use crate::policy::{Decision, decide};
use crate::probes::{LinkStatus, ProbeError, Probes};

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
fn config() -> DaemonConfig {
    let mut config = DaemonConfig::default();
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

/// Return a shutdown receiver whose sender is already gone.
fn closed_shutdown() -> watch::Receiver<bool> {
    let (_sender, receiver) = watch::channel(false);
    receiver
}

/// Return the shutdown trigger and the receiver that the daemon watches.
fn shutdown_pair() -> (watch::Sender<bool>, watch::Receiver<bool>) {
    watch::channel(false)
}

/// Run one daemon until the driver fires the shutdown trigger.
///
/// # Errors
///
/// Return an error when the daemon stops before the trigger fires.
async fn run_for(
    daemon: Daemon<RecordingClient, FakeProbes>,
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

/// Capture the process log lines into one shared buffer.
#[derive(Debug, Clone, Default)]
struct CaptureWriter(Arc<Mutex<Vec<u8>>>);

impl io::Write for CaptureWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .expect("the capture lock is not poisoned")
            .extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for CaptureWriter {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

impl CaptureWriter {
    /// Return the captured bytes as text.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("the capture lock is not poisoned"))
            .into_owned()
    }
}

/// Install one capturing subscriber on the current thread.
fn capture_logs() -> (CaptureWriter, tracing::subscriber::DefaultGuard) {
    let writer = CaptureWriter::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(writer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .finish();
    (writer, tracing::subscriber::set_default(subscriber))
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

#[tokio::test]
async fn test_daemon_login_network_error_exits_five() {
    // Arrange
    let (mut client, record) = recording();
    client
        .login_scripts
        .push_back(Script::Return(Err(ApiError::Connection(
            "refused".to_owned(),
        ))));

    // Act
    let status = Daemon::new(client, FakeProbes::up(), config(), closed_shutdown())
        .run()
        .await;

    // Assert
    assert_eq!(status, ExitStatus::Network);
    assert_eq!(counts(&record), (1, 0, 0, 0));
}

#[tokio::test]
async fn test_daemon_login_protocol_error_exits_five() {
    // Arrange
    let (mut client, record) = recording();
    client
        .login_scripts
        .push_back(Script::Return(Err(ApiError::Protocol(
            "undecodable reply".to_owned(),
        ))));

    // Act
    let status = Daemon::new(client, FakeProbes::up(), config(), closed_shutdown())
        .run()
        .await;

    // Assert
    assert_eq!(status, ExitStatus::Network);
    assert_eq!(counts(&record), (1, 0, 0, 0));
}

#[tokio::test(start_paused = true)]
async fn test_daemon_shutdown_during_startup_login_skips_logout() {
    // Arrange — the startup login never returns.
    let (mut client, record) = recording();
    client.login_scripts.push_back(Script::Pending);
    let (shutdown, receiver) = shutdown_pair();

    // Act — the trigger fires while the startup login is pending.
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), receiver),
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
    let (shutdown, receiver) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), receiver),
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
    let (shutdown, receiver) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), receiver),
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
    let (_shutdown, receiver) = shutdown_pair();

    // Act
    let status = Daemon::new(client, FakeProbes::up(), config(), receiver)
        .run()
        .await;

    // Assert
    assert_eq!(status, ExitStatus::Authentication);
    assert_eq!(counts(&record), (4, 1, 3, 0));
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
    let (shutdown, receiver) = shutdown_pair();
    let started = Instant::now();

    // Act — the trigger fires while the re-login is still pending.
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), receiver),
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
    let (shutdown, receiver) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), receiver),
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
    let (shutdown, receiver) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), receiver),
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
    let (shutdown, receiver) = shutdown_pair();
    let started = Instant::now();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), receiver),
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
    let (shutdown, receiver) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), receiver),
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
    let (shutdown, receiver) = shutdown_pair();
    let started = Instant::now();

    // Act
    let run = Daemon::new(client, FakeProbes::up(), config(), receiver).run();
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
    let (shutdown, receiver) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config(), receiver),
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
    let (shutdown, receiver) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, FakeProbes::up(), config, receiver),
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
    let interval = tick_interval(&config);

    // Assert
    assert_eq!(interval, Duration::from_secs(1));
}

#[test]
fn test_daemon_tick_interval_negative_uses_one_second() {
    // Arrange
    let mut config = config();
    config.daemon.interval_secs = -5;

    // Act
    let interval = tick_interval(&config);

    // Assert
    assert_eq!(interval, Duration::from_secs(1));
}

#[test]
fn test_daemon_login_never_logs_password() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let password = "hunter2-correct-horse-battery"; // gitleaks:allow - test-only fake credential
    let settings = client_config(&config(), password);

    // Act
    log_startup(&settings, Duration::from_secs(60));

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

/// Write one `daemon.toml` and return its path.
fn write_config(dir: &Path, body: &str) -> Result<PathBuf, io::Error> {
    let path = dir.join("daemon.toml");
    fs::write(&path, body)?;
    Ok(path)
}

/// Build a configuration body that passes validation for one private dir.
fn valid_body(dir: &Path) -> String {
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
        .expect("make the temporary directory private");
    format!(
        "[modem]\nhost = \"192.168.1.1\"\n[control]\nsocket_path = \"{}\"\n",
        dir.join("daemon.sock").display()
    )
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
fn test_daemon_startup_unresolvable_config_path_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let cli = Cli::try_parse_from(["sagemcom-daemon"])?;

    // Act
    let (outcome, stderr) = prepare_with(&cli, &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Usage);
    assert!(stderr.contains("--config"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_invalid_port_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), "[modem]\nhost = \"192.168.1.1\"\nport = 0\n")?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Usage);
    assert!(stderr.contains("modem.port"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_missing_config_file_warns_and_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("absent.toml");

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Usage);
    assert!(stderr.contains("not found"), "stderr: {stderr}");
    assert!(stderr.contains("sagemcom-daemon init"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_unreadable_config_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(dir.path()), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Usage);
    assert!(stderr.contains("cannot read"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_unknown_key_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), "[daemon]\nbogus = 1\n")?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Usage);
    assert!(stderr.contains("cannot parse"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_missing_secret_exits_three() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_body(dir.path()))?;

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Authentication);
    assert!(stderr.contains("no password"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_valid_inputs_prepare_ready() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_body(dir.path()))?;
    let env = |name: &str| match name {
        "SAGEMCOM_PASSWORD" => Some("hunter2".to_owned()),
        _ => None,
    };

    // Act
    let (outcome, stderr) = prepare_with(&startup_cli(&path), &env)?;

    // Assert
    let PreparedOutcome::Ready(prepared) = outcome else {
        panic!("the prelude must be ready");
    };
    assert_eq!(prepared.config.modem.host, "192.168.1.1");
    assert_eq!(prepared.password.expose_secret(), "hunter2");
    assert_eq!(stderr, "");
    Ok(())
}

#[test]
fn test_daemon_startup_reads_env_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_body(dir.path()))?;
    let env_file = dir.path().join(".env");
    fs::write(&env_file, "SAGEMCOM_PASSWORD=from-file\n")?;
    fs::set_permissions(&env_file, fs::Permissions::from_mode(0o600))?;
    let cli = Cli::try_parse_from([
        "sagemcom-daemon",
        "--config",
        path.to_str().expect("the temporary path is UTF-8"),
        "--env-file",
        env_file.to_str().expect("the temporary path is UTF-8"),
    ])?;

    // Act
    let (outcome, _) = prepare_with(&cli, &no_env)?;

    // Assert
    let PreparedOutcome::Ready(prepared) = outcome else {
        panic!("the prelude must be ready");
    };
    assert_eq!(prepared.password.expose_secret(), "from-file");
    Ok(())
}

#[test]
fn test_daemon_startup_loose_env_file_exits_three() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_body(dir.path()))?;
    let env_file = dir.path().join(".env");
    fs::write(&env_file, "SAGEMCOM_PASSWORD=from-file\n")?;
    fs::set_permissions(&env_file, fs::Permissions::from_mode(0o644))?;
    let cli = Cli::try_parse_from([
        "sagemcom-daemon",
        "--config",
        path.to_str().expect("the temporary path is UTF-8"),
        "--env-file",
        env_file.to_str().expect("the temporary path is UTF-8"),
    ])?;

    // Act
    let (outcome, stderr) = prepare_with(&cli, &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Authentication, "stderr: {stderr}");
    assert!(stderr.contains("chmod 600"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_daemon_startup_missing_explicit_env_file_exits_three() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_body(dir.path()))?;
    let env_file = dir.path().join("absent.env");
    let cli = Cli::try_parse_from([
        "sagemcom-daemon",
        "--config",
        path.to_str().expect("the temporary path is UTF-8"),
        "--env-file",
        env_file.to_str().expect("the temporary path is UTF-8"),
    ])?;

    // Act
    let (outcome, stderr) = prepare_with(&cli, &no_env)?;

    // Assert
    let PreparedOutcome::Exit(status) = outcome else {
        panic!("the prelude must stop");
    };
    assert_eq!(status, ExitStatus::Authentication, "stderr: {stderr}");
    assert!(
        stderr.contains("cannot read the env file"),
        "stderr: {stderr}"
    );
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
    assert_eq!(status, ExitStatus::Usage);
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

#[test]
fn test_wan_step_transport_error_is_transport_error() {
    // Arrange — a connection failure is not an auth failure.
    let result = Err(ApiError::Connection("refused".to_owned()));

    // Act
    let outcome = wan_outcome(result);

    // Assert
    assert_eq!(outcome, Err(StepError::Transport));
}

#[test]
fn test_wan_step_auth_error_propagates_for_relogin() {
    // Arrange — an expired session must trigger one re-login, not a failure.
    let result = Err(ApiError::Authentication("expired".to_owned()));

    // Act
    let outcome = wan_outcome(result);

    // Assert
    assert_eq!(outcome, Err(StepError::Relogin));
}

#[test]
fn test_wan_step_not_supported_in_rest_is_unknown() {
    // Arrange — a REST-only firmware exposes no legacy WAN status.
    let result = Err(ApiError::NotSupportedInRest("wan status".to_owned()));

    // Act
    let outcome = wan_outcome(result);

    // Assert — an unsupported firmware must not count as a WAN fault.
    assert_eq!(outcome, Ok(WanOutcome::Unknown));
}

#[test]
fn test_wan_step_unknown_path_is_unknown() {
    // Arrange — a firmware without the legacy WAN status path.
    let result = Err(ApiError::UnknownPath("Wan/Status".to_owned()));

    // Act
    let outcome = wan_outcome(result);

    // Assert — rule 4: an unknown path is an unknown WAN, not a fault.
    assert_eq!(outcome, Ok(WanOutcome::Unknown));
}

#[tokio::test]
async fn daemon_site_client_build_error_counts_nothing() {
    // Arrange — a probe client build failure is not a remote fault.
    let (mut client, _client_record) = recording();
    let (mut probes, _probe_record) = fake_probes();
    probes.sites = Err(ProbeError::Client {
        message: "cannot build the probe client".to_owned(),
    });
    let cfg = config();
    let now = Instant::now();

    // Act
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);
    let outcome = cycle.run(now).await;

    // Assert
    assert_eq!(
        (outcome, cycle.policy.consecutive_failures()),
        (CycleOutcome::Finished, 0)
    );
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
    let cfg = config();
    let now = Instant::now();

    // Act
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);
    let outcome = cycle.run(now).await;

    // Assert — one modem and one site call, and a passing site keeps the cycle clean.
    assert_eq!(
        (
            outcome,
            probe_counts(&probe_record),
            cycle.policy.consecutive_failures()
        ),
        (CycleOutcome::Finished, (1, 1, 1), 0)
    );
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
    let cfg = config();
    let now = Instant::now();

    // Act
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);
    let outcome = cycle.run(now).await;

    // Assert — the unknown WAN counts nothing and the site result decides.
    assert_eq!(
        (
            outcome,
            probe_counts(&probe_record),
            cycle.policy.consecutive_failures()
        ),
        (CycleOutcome::Finished, (1, 1, 1), 0)
    );
}

#[tokio::test]
async fn daemon_site_failure_counts_one_failure() {
    // Arrange — link, modem and WAN are up, and every site fails.
    let (mut client, _client_record) = recording();
    let (mut probes, _probe_record) = fake_probes();
    probes.sites = Ok(false);
    let cfg = config();
    let now = Instant::now();

    // Act
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);
    cycle.run(now).await;

    // Assert — the ladder failure counts exactly one failure.
    assert_eq!(cycle.policy.consecutive_failures(), 1);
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
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);

    // Act
    let outcome = cycle.run(Instant::now()).await;

    // Assert — a re-login is not a failure, so nothing counts and no reboot fires.
    assert_eq!(
        (
            outcome,
            cycle.policy.consecutive_failures(),
            counts(&record).3
        ),
        (CycleOutcome::Relogin, 0, 0)
    );
}

#[tokio::test]
async fn daemon_link_down_changes_nothing() {
    // Arrange — a down link with a threshold of one.
    let (mut client, client_record) = recording();
    let (mut probes, probe_record) = fake_probes();
    probes.link = Ok(LinkStatus::Down);
    let cfg = config();
    let now = Instant::now();

    // Act
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);
    let outcome = cycle.run(now).await;

    // Assert — no modem, WAN or site call, and no counter moves.
    assert_eq!(
        (
            outcome,
            counts(&client_record),
            probe_counts(&probe_record),
            cycle.policy.consecutive_failures()
        ),
        (CycleOutcome::Finished, (0, 0, 0, 0), (1, 0, 0), 0)
    );
}

#[tokio::test]
async fn daemon_link_probe_error_counts_nothing() {
    // Arrange — interface enumeration fails, which is not a remote fault.
    let (mut client, _client_record) = recording();
    let (mut probes, _probe_record) = fake_probes();
    probes.link = Err(ProbeError::Enumeration {
        message: "cannot list the interfaces".to_owned(),
    });
    let cfg = config();
    let now = Instant::now();

    // Act
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);
    let outcome = cycle.run(now).await;

    // Assert
    assert_eq!(
        (outcome, cycle.policy.consecutive_failures()),
        (CycleOutcome::Finished, 0)
    );
}

#[tokio::test]
async fn daemon_modem_down_short_circuits() {
    // Arrange — the modem probe fails below the default threshold.
    let (mut client, client_record) = recording();
    let (mut probes, probe_record) = fake_probes();
    probes.modem = false;
    let cfg = config();
    let now = Instant::now();

    // Act
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);
    let outcome = cycle.run(now).await;

    // Assert — no WAN and no site call; the cycle counts exactly one failure.
    assert_eq!(
        (
            outcome,
            counts(&client_record),
            probe_counts(&probe_record),
            cycle.policy.consecutive_failures()
        ),
        (CycleOutcome::Finished, (0, 0, 0, 0), (1, 1, 0), 1)
    );
}

#[tokio::test]
async fn daemon_reboot_after_threshold() {
    // Arrange — two failures reach a threshold of two.
    let now = Instant::now();
    let (mut client, record) = recording();
    let (probes, _probe_record) = fake_probes();
    let mut cfg = config();
    cfg.daemon.failure_threshold = 2;
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);
    cycle.policy.record_failure(now);
    cycle.policy.record_failure(now);
    let decision = decide(now, &cycle.policy, &cycle.policy_config);

    // Act
    cycle.maybe_reboot(decision, now).await;
    let reboots = counts(&record).3;

    // Assert — one call, the counter resets and the cooldown starts.
    assert_eq!(
        (
            reboots,
            cycle.policy.consecutive_failures(),
            cycle.policy.is_cooling(now)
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
    let (shutdown, receiver) = shutdown_pair();

    // Act
    let status = run_for(Daemon::new(client, probes, cfg, receiver), shutdown, 3_500)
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
    let (shutdown, receiver) = shutdown_pair();

    // Act
    let status = run_for(Daemon::new(client, probes, cfg, receiver), shutdown, 5_500)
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
    let (mut client, record) = recording();
    let (probes, _probe_record) = fake_probes();
    let cfg = config();
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);

    // Act
    cycle.maybe_reboot(Decision::SkipCooldown, now).await;
    let reboots = counts(&record).3;

    // Assert
    assert_eq!(reboots, 0);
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
    cfg.daemon.max_reboots_per_day = 12;
    let (shutdown, receiver) = shutdown_pair();

    // Act
    let status = run_for(Daemon::new(client, probes, cfg, receiver), shutdown, 14_500)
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
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);
    cycle.policy.record_failure(now);

    // Act
    cycle.maybe_reboot(Decision::Reboot, now).await;
    let reboots = counts(&record).3;

    // Assert — one attempt and no retry; the attempt is recorded before the
    // call, so the counter resets and the cooldown starts even on failure.
    assert_eq!(
        (
            reboots,
            cycle.policy.consecutive_failures(),
            cycle.policy.is_cooling(now)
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
    let mut cycle = Cycle::new(&mut client, &probes, &cfg);

    // Act — two failing cycles one second apart.
    cycle.count_failure(now).await;
    let later = now + Duration::from_secs(1);
    cycle.count_failure(later).await;
    let reboots = counts(&record).3;

    // Assert — the recorded attempt suppresses the second cycle, so exactly
    // one call was made over the two failures.
    assert_eq!(
        (
            reboots,
            cycle.policy.consecutive_failures(),
            cycle.policy.is_cooling(later)
        ),
        (1, 0, true)
    );
}

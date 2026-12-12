// SPDX-License-Identifier: MIT

//! Unit tests for the control socket lifecycle, the peer check and the error
//! envelope.
//!
//! Every test binds a `tempfile` path; no test touches the operator's default
//! socket.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use sagemcom_api::{ApiError, BoxFuture, WanStats, WanStatus};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::watch;
use tokio::time::Instant;

use super::{
    ApiFailure, ControlError, ErrorType, RebootRequest, bind_with_home, error_body, get_config,
    get_status, peer_allowed, post_check, post_reboot, post_reload, post_stop, take_cycle_lock,
};
use sagemcom_config::{Config, HiddenString, template};

use crate::client::ModemClient;
use crate::probes::{LinkStatus, ProbeError, Probes};
use crate::state::{CycleOrigin, RebootReason, Shared, check_body, policy_config};
use crate::test_util::capture_logs;

/// Select the WAN result that one fake client reports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum WanMode {
    /// Report a WAN status of up.
    #[default]
    Up,
    /// Report a transport failure.
    TransportError,
}

/// Record the modem calls that one fake client saw.
#[derive(Debug, Default)]
struct FakeClient {
    /// Count the reboot calls.
    reboots: Arc<Mutex<u32>>,
    /// Select the WAN result.
    wan: WanMode,
    /// Report whether the reboot call fails.
    reboot_fails: bool,
}

impl ModemClient for FakeClient {
    fn login(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }

    fn logout(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }

    fn wan_status(&mut self) -> BoxFuture<'_, Result<WanStatus, ApiError>> {
        let result = match self.wan {
            WanMode::Up => Ok(wan_up()),
            WanMode::TransportError => Err(ApiError::Connection("refused".to_owned())),
        };
        Box::pin(async move { result })
    }

    fn reboot(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        let reboots = Arc::clone(&self.reboots);
        let fails = self.reboot_fails;
        Box::pin(async move {
            *reboots.lock().expect("the reboot record is not poisoned") += 1;
            if fails {
                Err(ApiError::Connection("refused".to_owned()))
            } else {
                Ok(())
            }
        })
    }
}

/// Report the probe results that one fake probe set returns.
#[derive(Debug, Clone)]
struct FakeProbes {
    /// Report the link result.
    link: LinkStatus,
    /// Report the modem result.
    modem: bool,
    /// Report the site result.
    sites: bool,
}

impl FakeProbes {
    /// Build a probe set whose steps all pass.
    fn up() -> Self {
        Self {
            link: LinkStatus::Up,
            modem: true,
            sites: true,
        }
    }
}

impl Probes for FakeProbes {
    fn link(&self, _interface: &str) -> Result<LinkStatus, ProbeError> {
        Ok(self.link)
    }

    fn modem<'a>(&'a self, _host: &'a str, _port: u16, _timeout: Duration) -> BoxFuture<'a, bool> {
        let modem = self.modem;
        Box::pin(async move { modem })
    }

    fn sites(
        &self,
        _sites: &[String],
        _timeout: Duration,
    ) -> BoxFuture<'_, Result<bool, ProbeError>> {
        let sites = self.sites;
        Box::pin(async move { Ok(sites) })
    }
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

/// Build a validated configuration with a one-second interval.
fn config() -> Config {
    let mut config = Config::default();
    config.daemon.interval_secs = 1;
    config.modem.host = "192.168.1.1".to_owned();
    config
}

/// Build a complete valid configuration with a socket in `dir`.
fn reloadable_config(dir: &Path) -> Config {
    let mut config = config();
    config.modem.user = "admin".to_owned();
    config.modem.password = HiddenString::from("hunter2");
    config.control.socket_path = dir.join("control.sock").to_string_lossy().into_owned();
    config
}

/// Write one configuration with mode 0600 and return its path.
fn write_config(dir: &Path, config: &Config) -> Result<PathBuf, std::io::Error> {
    let path = dir.join("config.toml");
    fs::write(&path, template::render(config))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

/// Build a validated configuration whose weekly timer is armed.
fn weekly_config() -> Config {
    let mut config = config();
    config.daemon.scheduled_reboot_weekday = "wed".to_owned();
    config.daemon.scheduled_reboot_time = "08:00".to_owned();
    config
}

/// Build one shared runtime from a fake client and a fake probe set.
fn shared(client: FakeClient, probes: FakeProbes) -> Arc<Shared> {
    shared_with(client, probes, config())
}

/// Build one shared runtime with an explicit configuration.
fn shared_with(client: FakeClient, probes: FakeProbes, config: Config) -> Arc<Shared> {
    shared_with_path(client, probes, config, PathBuf::new())
}

/// Build one shared runtime with an explicit configuration path.
#[expect(
    clippy::too_many_arguments,
    reason = "the four startup inputs of one shared runtime are the whole input"
)]
fn shared_with_path(
    client: FakeClient,
    probes: FakeProbes,
    config: Config,
    path: PathBuf,
) -> Arc<Shared> {
    let (shutdown, _receiver) = watch::channel(false);
    Arc::new(Shared::new(
        Box::new(client),
        Box::new(probes),
        config,
        path,
        shutdown,
    ))
}

/// Return the reboot calls that one fake client recorded.
fn reboot_count(reboots: &Arc<Mutex<u32>>) -> u32 {
    *reboots.lock().expect("the reboot record is not poisoned")
}

/// Return a temporary directory that the daemon may use as a socket parent.
///
/// `TempDir::new` creates the directory with the process umask, so the test
/// narrows it to mode 0700 the way the daemon's bind would.
fn private_dir() -> TempDir {
    let dir = TempDir::new().expect("a temporary directory");
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))
        .expect("the parent mode is private");
    dir
}

/// Return the short socket path inside one temporary directory.
fn socket_path(dir: &TempDir) -> std::path::PathBuf {
    dir.path().join("control.sock")
}

/// Return the permission bits of one path.
fn mode_of(path: &std::path::Path) -> u32 {
    fs::metadata(path)
        .expect("the path has metadata")
        .permissions()
        .mode()
        & 0o777
}

#[tokio::test]
async fn test_control_parent_mode_rejects_group_access() {
    // Arrange — a parent that the group can enter is not private.
    let dir = private_dir();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o750))
        .expect("the parent mode is set");

    // Act
    let error = bind_with_home(&socket_path(&dir), None)
        .await
        .expect_err("a group-accessible parent is refused");

    // Assert
    assert!(
        matches!(error, ControlError::ParentNotPrivate { .. }),
        "unexpected error: {error}"
    );
}

#[tokio::test]
async fn test_control_stale_socket_is_unlinked() {
    // Arrange — a socket that no process listens on any more.
    let dir = private_dir();
    let path = socket_path(&dir);
    {
        let stale = UnixListener::bind(&path).expect("the stale socket is bound");
        drop(stale);
    }
    assert!(path.exists(), "the stale socket file stays behind");

    // Act
    let bound = bind_with_home(&path, None)
        .await
        .expect("a stale socket is replaced");

    // Assert — the stale file is gone, the new socket is private and ours.
    assert_eq!(mode_of(&path), 0o600);
    assert_eq!(bound.path(), path);
    bound.unlink_if_ours().expect("the bound socket is removed");
    assert!(!path.exists(), "the shutdown unlink removes the socket");
}

#[tokio::test]
async fn test_control_live_socket_is_refused() {
    // Arrange — a listener that is still accepting connections.
    let dir = private_dir();
    let path = socket_path(&dir);
    let live = UnixListener::bind(&path).expect("the live socket is bound");

    // Act
    let error = bind_with_home(&path, None)
        .await
        .expect_err("a live socket is refused");

    // Assert — the live socket is never unlinked.
    assert!(
        matches!(error, ControlError::LiveSocket { .. }),
        "unexpected error: {error}"
    );
    assert!(path.exists(), "a live socket must survive the refusal");
    drop(live);
}

#[tokio::test]
async fn test_control_non_socket_path_is_refused() {
    // Arrange — a regular file at the configured path.
    let dir = private_dir();
    let path = socket_path(&dir);
    fs::write(&path, b"not a socket").expect("the file is written");

    // Act
    let error = bind_with_home(&path, None)
        .await
        .expect_err("a non-socket path is refused");

    // Assert — the file is neither unlinked nor overwritten.
    assert!(
        matches!(error, ControlError::NotASocket { .. }),
        "unexpected error: {error}"
    );
    assert_eq!(
        fs::read(&path).expect("the file still exists"),
        b"not a socket"
    );
}

#[test]
fn test_peer_allowed_accepts_same_uid() {
    // Arrange and act
    let allowed = peer_allowed(Some(501), 501);

    // Assert — the daemon's own uid may use the socket.
    assert!(allowed);
}

#[test]
fn test_peer_allowed_rejects_mismatch() {
    // Arrange — a foreign uid and an unreadable credential.
    // Act and assert — neither may use the socket.
    assert!(!peer_allowed(Some(502), 501));
    assert!(!peer_allowed(None, 501));
}

#[test]
fn control_error_body() {
    // Arrange — a validation error that names its field.
    // Act
    let body = error_body(
        ErrorType::Validation,
        "daemon.interval_secs must be > 0",
        Some("daemon.interval_secs"),
    );

    // Assert — the exact bytes of the documented envelope.
    assert_eq!(
        body.as_bytes(),
        br#"{"error":{"type":"validation","message":"daemon.interval_secs must be > 0","field":"daemon.interval_secs"}}"#
    );
}

#[test]
fn test_error_body_escapes_non_ascii() {
    // Arrange — a message with a Latin-1 scalar and an astral scalar.
    // Act
    let body = error_body(ErrorType::Internal, "café 😀", None);

    // Assert — ASCII escaping with lower-case hex and a surrogate pair.
    assert_eq!(
        body.as_bytes(),
        br#"{"error":{"type":"internal","message":"caf\u00e9 \ud83d\ude00"}}"#
    );
}

#[tokio::test]
async fn test_control_creates_a_private_parent() {
    // Arrange — a parent directory that does not exist yet.
    let dir = private_dir();
    let parent = dir.path().join("private");

    // Act
    let bound = bind_with_home(&parent.join("control.sock"), None)
        .await
        .expect("a missing parent is created");

    // Assert — the created parent is private and the socket is private.
    assert_eq!(mode_of(&parent), 0o700);
    assert_eq!(mode_of(bound.path()), 0o600);
}

#[tokio::test]
async fn test_control_overlong_path_is_refused() {
    // Arrange — a file name that pushes the path past the platform ceiling.
    let dir = private_dir();
    let path = dir.path().join("a".repeat(200));

    // Act
    let error = bind_with_home(&path, None)
        .await
        .expect_err("an over-long path is refused");

    // Assert
    assert!(
        matches!(error, ControlError::PathTooLong { .. }),
        "unexpected error: {error}"
    );
}

#[tokio::test]
async fn test_control_unlink_keeps_a_foreign_socket() {
    // Arrange — two binds of the same path, and the first file removed.
    let dir = private_dir();
    let path = socket_path(&dir);
    let first = bind_with_home(&path, None)
        .await
        .expect("the first bind succeeds");
    fs::remove_file(&path).expect("the first socket file is removed");
    first
        .unlink_if_ours()
        .expect("an absent path is not an error");
    let second = bind_with_home(&path, None)
        .await
        .expect("the second bind succeeds");

    // Act — the first handle tries to unlink a socket it does not own.
    first
        .unlink_if_ours()
        .expect("a foreign inode is left alone");

    // Assert — only the second handle removes the path.
    assert!(path.exists(), "a foreign socket must survive the unlink");
    second
        .unlink_if_ours()
        .expect("the second socket is removed");
    assert!(!path.exists());
}

#[tokio::test]
async fn test_control_unreadable_home_is_refused() {
    // Arrange — a home directory that cannot be read for the owner anchor.
    let dir = private_dir();
    let home = dir.path().join("missing-home");
    let path = socket_path(&dir);

    // Act
    let error = bind_with_home(&path, Some(&home))
        .await
        .expect_err("an unreadable home refuses the bind");

    // Assert
    assert!(
        matches!(error, ControlError::Home { .. }),
        "unexpected error: {error}"
    );
}

#[tokio::test]
async fn control_check_busy() {
    // Arrange — a cycle already holds the shared lock.
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, FakeProbes::up());
    let _guard = shared.cycle_lock().lock().await;

    // Act
    let failure = post_check(State(Arc::clone(&shared)))
        .await
        .expect_err("a running cycle makes a check busy");

    // Assert — the request is a 409 busy, never queued behind the cycle.
    assert_eq!(failure.status(), StatusCode::CONFLICT);
    assert_eq!(failure.kind(), ErrorType::Busy);
    assert_eq!(
        failure.body(),
        r#"{"error":{"type":"busy","message":"a cycle is already running"}}"#
    );
    assert_eq!(reboot_count(&reboots), 0);
}

#[tokio::test]
async fn control_check_modem_failure_502() {
    // Arrange — a modem that does not answer the probe.
    let probes = FakeProbes {
        modem: false,
        ..FakeProbes::up()
    };
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, probes);

    // Act
    let failure = post_check(State(shared))
        .await
        .expect_err("a stopped modem makes the check a 502");

    // Assert — the transport abort is a 502 modem, and a manual check does not
    // actuate the reboot even below the threshold.
    assert_eq!(failure.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(failure.kind(), ErrorType::Modem);
    assert_eq!(failure.field(), None);
    assert_eq!(reboot_count(&reboots), 0);
}

#[tokio::test]
async fn control_check_wan_failure_502() {
    // Arrange — a modem that answers but whose WAN call fails.
    let client = FakeClient {
        wan: WanMode::TransportError,
        ..FakeClient::default()
    };
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, FakeProbes::up());

    // Act
    let failure = post_check(State(shared))
        .await
        .expect_err("a WAN transport failure makes the check a 502");

    // Assert
    assert_eq!(failure.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(failure.kind(), ErrorType::Modem);
    assert_eq!(reboot_count(&reboots), 0);
}

#[tokio::test]
async fn control_check_failure_200() {
    // Arrange — every step runs, but the site step fails.
    let probes = FakeProbes {
        sites: false,
        ..FakeProbes::up()
    };
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, probes);

    // Act
    let Json(body) = post_check(State(shared))
        .await
        .expect("a completed failing cycle is a 200");

    // Assert — the report says failed and the step literal is pinned.
    assert_eq!(body.get("ok"), Some(&Value::from(false)));
    assert_eq!(body["steps"]["sites"], Value::from("failed"));
    assert_eq!(body["steps"]["link"], Value::from("up"));
    assert_eq!(body["steps"]["modem"], Value::from("ok"));
    assert_eq!(reboot_count(&reboots), 0);
}

#[tokio::test]
async fn control_check_success_snapshot() {
    // Arrange — every step passes.
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, FakeProbes::up());

    // Act
    let Json(body) = post_check(State(Arc::clone(&shared)))
        .await
        .expect("a passing cycle is a 200");

    // Assert — the response is exactly the report that the status published.
    let report = shared
        .status_snapshot()
        .last_check
        .expect("a completed cycle publishes a report");
    assert!(report.ok);
    assert_eq!(body, check_body(&report));
    assert_eq!(reboot_count(&reboots), 0);
}

#[tokio::test]
async fn control_check_manual_does_not_reboot() {
    // Arrange — a dead modem and a threshold of one.
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let probes = FakeProbes {
        modem: false,
        ..FakeProbes::up()
    };
    let mut config = config();
    config.daemon.failure_threshold = 1;
    let shared = shared_with(client, probes, config);

    // Act — the manual check reaches the threshold.
    let failure = post_check(State(Arc::clone(&shared)))
        .await
        .expect_err("a stopped modem makes the check a 502");

    // Assert — the failure is counted but no reboot call is made.
    assert_eq!(failure.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(reboot_count(&reboots), 0);
    assert_eq!(shared.status_snapshot().consecutive_failures, 1);
}

#[tokio::test]
async fn control_check_next_cycle_reboots_after_manual_threshold() {
    // Arrange — a dead modem and a threshold of one.
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let probes = FakeProbes {
        modem: false,
        ..FakeProbes::up()
    };
    let mut config = config();
    config.daemon.failure_threshold = 1;
    let shared = shared_with(client, probes, config);

    // Act — the manual check reaches the threshold without actuating.
    let _failure = post_check(State(Arc::clone(&shared)))
        .await
        .expect_err("a stopped modem makes the check a 502");
    assert_eq!(reboot_count(&reboots), 0);

    // Act — the next scheduled cycle decides.
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the scheduled cycle records the second failure and reboots once.
    assert!(run.aborted);
    assert_eq!(reboot_count(&reboots), 1);
    assert_eq!(shared.status_snapshot().consecutive_failures, 0);
}

#[tokio::test]
async fn control_reboot_requires_confirm() {
    // Arrange — a patch that does not confirm.
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, FakeProbes::up());

    // Act
    let failure = post_reboot(State(shared), Ok(Json(RebootRequest { confirm: false })))
        .await
        .expect_err("a reboot without confirm is refused");

    // Assert — a 400 that names confirm, and no call reached the modem.
    assert_eq!(failure.status(), StatusCode::BAD_REQUEST);
    assert_eq!(failure.kind(), ErrorType::Validation);
    assert_eq!(failure.field(), Some("confirm"));
    assert_eq!(reboot_count(&reboots), 0);
}

#[tokio::test]
async fn control_reboot_cap() {
    // Arrange — twelve reboots already fill the default rolling cap.
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, FakeProbes::up());
    let values = policy_config(&shared.config());
    let now = Instant::now();
    {
        let mut policy = shared.policy();
        for _ in 0..12 {
            assert!(policy.request_manual(now, &values), "the cap has room");
        }
    }

    // Act
    let failure = post_reboot(State(shared), Ok(Json(RebootRequest { confirm: true })))
        .await
        .expect_err("a full cap refuses the reboot");

    // Assert — a 409 cap and no new modem call.
    assert_eq!(failure.status(), StatusCode::CONFLICT);
    assert_eq!(failure.kind(), ErrorType::Cap);
    assert_eq!(reboot_count(&reboots), 0);
}

#[tokio::test]
async fn control_reboot_one_call() {
    // Arrange — an empty policy well below the cap.
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, FakeProbes::up());

    // Act
    let (status, Json(body)) = post_reboot(
        State(Arc::clone(&shared)),
        Ok(Json(RebootRequest { confirm: true })),
    )
    .await
    .expect("an allowed reboot is accepted");

    // Assert — a 202, exactly one modem call, and a manual record.
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body, json!({"accepted": true}));
    assert_eq!(reboot_count(&reboots), 1);
    let last = shared
        .status_snapshot()
        .last_reboot
        .expect("the manual reboot is recorded");
    assert_eq!(last.reason, RebootReason::Manual);
}

#[tokio::test(start_paused = true)]
async fn control_reboot_defers_the_scheduled_timer() {
    // Arrange — a due slot and a 60-second scheduled interval.
    let client = FakeClient::default();
    let mut config = config();
    config.daemon.scheduled_reboot_secs = 60;
    let shared = shared_with(client, FakeProbes::up(), config);
    let now = Instant::now();
    *shared.scheduled_next() = Some(now);

    // Act
    let (status, _body) = post_reboot(
        State(Arc::clone(&shared)),
        Ok(Json(RebootRequest { confirm: true })),
    )
    .await
    .expect("an allowed reboot is accepted");

    // Assert — a successful manual reboot moves the timer one interval on.
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(
        *shared.scheduled_next(),
        Some(now + Duration::from_secs(60))
    );
}

#[tokio::test(start_paused = true)]
async fn control_reboot_defers_the_weekly_timer() {
    // Arrange — a weekly slot one minute ahead and a weekly schedule.
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared_with(client, FakeProbes::up(), weekly_config());
    let now = SystemTime::now();
    let due = now + Duration::from_secs(60);
    *shared.scheduled_weekly_next() = Some(due);

    // Act — the manual reboot succeeds.
    let (status, _body) = post_reboot(
        State(Arc::clone(&shared)),
        Ok(Json(RebootRequest { confirm: true })),
    )
    .await
    .expect("an allowed reboot is accepted");

    // Assert — the slot stays armed in the future.
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(reboot_count(&reboots), 1);
    let armed = shared
        .scheduled_weekly_next()
        .expect("the weekly timer stays armed");
    assert!(armed > now, "the weekly slot stays in the future");

    // Act — the next scheduled cycle runs.
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the deferred weekly slot did not fire.
    assert!(run.report.is_some_and(|report| report.ok));
    assert_eq!(reboot_count(&reboots), 1);
}

#[tokio::test]
async fn control_reboot_modem_failure_502() {
    // Arrange — a modem whose reboot call fails.
    let client = FakeClient {
        reboot_fails: true,
        ..FakeClient::default()
    };
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, FakeProbes::up());

    // Act
    let failure = post_reboot(State(shared), Ok(Json(RebootRequest { confirm: true })))
        .await
        .expect_err("a failed reboot is a 502");

    // Assert — the attempt is recorded once and never retried.
    assert_eq!(failure.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(failure.kind(), ErrorType::Modem);
    assert_eq!(reboot_count(&reboots), 1);
}

#[tokio::test]
async fn control_reboot_busy_409() {
    // Arrange — a cycle holds the shared lock.
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, FakeProbes::up());
    let _guard = shared.cycle_lock().lock().await;

    // Act
    let failure = post_reboot(
        State(Arc::clone(&shared)),
        Ok(Json(RebootRequest { confirm: true })),
    )
    .await
    .expect_err("a running cycle makes a reboot busy");

    // Assert
    assert_eq!(failure.status(), StatusCode::CONFLICT);
    assert_eq!(failure.kind(), ErrorType::Busy);
    assert_eq!(reboot_count(&reboots), 0);
}

#[tokio::test(start_paused = true)]
async fn test_control_check_refused_while_stuck() {
    // Arrange — the modem is inside a stuck cooldown.
    let (capture, _guard) = capture_logs();
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, FakeProbes::up());
    shared.mark_stuck(Duration::from_secs(3_600), 3);

    // Act
    let failure = post_check(State(Arc::clone(&shared)))
        .await
        .expect_err("a stuck modem refuses the check");

    // Assert — a 409 stuck before any modem I/O, and no cycle ran.
    assert_eq!(failure.status(), StatusCode::CONFLICT);
    assert_eq!(failure.kind(), ErrorType::Stuck);
    assert_eq!(failure.field(), None);
    assert_eq!(
        failure.body(),
        r#"{"error":{"type":"stuck","message":"the modem API is stuck; power-cycle it or wait for the stuck cooldown"}}"#
    );
    assert_eq!(reboot_count(&reboots), 0);
    assert_eq!(shared.status_snapshot().last_check, None);
    let text = capture.text();
    assert!(
        text.contains("reason=stuck"),
        "the stuck refusal is logged: {text}"
    );
}

#[tokio::test(start_paused = true)]
async fn test_control_reboot_refused_while_stuck() {
    // Arrange — the modem is inside a stuck cooldown.
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared(client, FakeProbes::up());
    shared.mark_stuck(Duration::from_secs(3_600), 3);

    // Act
    let failure = post_reboot(
        State(Arc::clone(&shared)),
        Ok(Json(RebootRequest { confirm: true })),
    )
    .await
    .expect_err("a stuck modem refuses the reboot");

    // Assert — a 409 stuck and no call reached the modem.
    assert_eq!(failure.status(), StatusCode::CONFLICT);
    assert_eq!(failure.kind(), ErrorType::Stuck);
    assert_eq!(
        failure.body(),
        r#"{"error":{"type":"stuck","message":"the modem API is stuck; power-cycle it or wait for the stuck cooldown"}}"#
    );
    assert_eq!(reboot_count(&reboots), 0);
    assert_eq!(shared.status_snapshot().last_reboot, None);
}

#[tokio::test(start_paused = true)]
async fn test_control_take_cycle_lock_refused_after_a_quarantine_began() {
    // Arrange — a cycle takes the lock, quarantines the modem and releases it
    // while the control request is still waiting for its turn.
    let shared = shared(FakeClient::default(), FakeProbes::up());
    let guard = shared.cycle_lock().lock().await;
    shared.mark_stuck(Duration::from_secs(3_600), 3);
    drop(guard);

    // Act — the post-lock check sees the quarantine that the early check
    // could not see.
    let failure = take_cycle_lock(&shared)
        .expect_err("the post-lock check refuses a quarantine that began first");

    // Assert — a 409 stuck before any modem I/O.
    assert_eq!(failure.status(), StatusCode::CONFLICT);
    assert_eq!(failure.kind(), ErrorType::Stuck);
    assert_eq!(
        failure.body(),
        r#"{"error":{"type":"stuck","message":"the modem API is stuck; power-cycle it or wait for the stuck cooldown"}}"#
    );
}

#[tokio::test(start_paused = true)]
async fn test_control_status_available_while_stuck() {
    // Arrange — the modem is inside a stuck cooldown.
    let shared = shared(FakeClient::default(), FakeProbes::up());
    shared.mark_stuck(Duration::from_secs(3_600), 3);

    // Act
    let Json(body) = get_status(State(shared)).await;

    // Assert — the status body stays available and carries no error envelope.
    assert_eq!(body["version"], Value::from(env!("CARGO_PKG_VERSION")));
    assert_eq!(body["wan_state"], Value::from("unknown"));
    assert!(
        body.get("uptime_secs").is_some(),
        "the status keeps the uptime: {body}"
    );
    assert!(
        body.get("error").is_none(),
        "the status must not be an error envelope: {body}"
    );
}

#[tokio::test]
async fn control_stop() {
    // Arrange — the shared sender is the one the loop and the server observe.
    let shared = shared(FakeClient::default(), FakeProbes::up());
    let mut receiver = shared.shutdown().subscribe();

    // Act
    let Json(body) = post_stop(State(Arc::clone(&shared))).await;

    // Assert — the response is the documented body and the channel carries true.
    assert_eq!(body, json!({"stopping": true}));
    assert!(receiver.changed().await.is_ok(), "the shutdown was sent");
    assert!(*receiver.borrow(), "the shutdown signal is true");
}

#[test]
fn test_api_failure_internal_is_500() {
    // Arrange — an unexpected daemon failure.
    let failure = ApiFailure::internal("boom");

    // Act and assert — the documented internal envelope at status 500.
    assert_eq!(failure.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failure.kind(), ErrorType::Internal);
    assert_eq!(
        failure.body(),
        r#"{"error":{"type":"internal","message":"boom"}}"#
    );
}

#[tokio::test]
async fn test_reload_without_a_path_is_500() {
    // Arrange — a runtime built without a configuration path.
    let shared = shared(FakeClient::default(), FakeProbes::up());

    // Act
    let failure = post_reload(State(shared))
        .await
        .expect_err("an empty config path is an internal failure");

    // Assert — the documented internal envelope, not a validation error.
    assert_eq!(failure.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failure.kind(), ErrorType::Internal);
    assert!(
        failure.message().contains("no configuration path"),
        "message: {}",
        failure.message()
    );
}

#[tokio::test]
async fn control_config_get_redacts_the_password() {
    // Arrange
    let mut config = config();
    config.modem.password = HiddenString::from("supersecret");
    let shared = shared_with(FakeClient::default(), FakeProbes::up(), config);

    // Act
    let Json(body) = get_config(State(shared)).await;

    // Assert
    assert_eq!(body["modem"]["password"], Value::from("***"));
    assert_eq!(body["modem"]["host"], Value::from("192.168.1.1"));
    assert!(
        !body.to_string().contains("supersecret"),
        "the view must not leak the password: {body}"
    );
}

#[tokio::test]
async fn test_reload_applies_a_daemon_change_live() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the file and the live configuration start equal.
    let dir = private_dir();
    let mut config = reloadable_config(dir.path());
    let config_path = write_config(dir.path(), &config)?;
    let shared = shared_with_path(
        FakeClient::default(),
        FakeProbes::up(),
        config.clone(),
        config_path.clone(),
    );
    config.daemon.interval_secs = 30;
    write_config(dir.path(), &config)?;

    // Act
    let Json(body) = post_reload(State(Arc::clone(&shared)))
        .await
        .expect("a valid file reloads");

    // Assert
    assert_eq!(shared.config().daemon.interval_secs, 30);
    assert_eq!(body["restart_required"], json!([]));
    assert_eq!(body["config"]["daemon"]["interval_secs"], Value::from(30));
    Ok(())
}

#[tokio::test]
async fn test_reload_reports_restart_required_for_a_modem_change()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a valid file with a different modem host and user.
    let dir = private_dir();
    let config = reloadable_config(dir.path());
    let config_path = write_config(dir.path(), &config)?;
    let shared = shared_with_path(
        FakeClient::default(),
        FakeProbes::up(),
        config.clone(),
        config_path,
    );
    let mut updated = config;
    updated.modem.host = "192.168.1.2".to_owned();
    updated.modem.user = "operator-secret".to_owned();
    write_config(dir.path(), &updated)?;

    // Act
    let Json(body) = post_reload(State(Arc::clone(&shared)))
        .await
        .expect("a valid file reloads");

    // Assert
    assert_eq!(
        body["restart_required"],
        json!(["modem.host", "modem.user"])
    );
    assert_eq!(shared.config().modem.host, "192.168.1.2");
    Ok(())
}

#[tokio::test]
async fn test_reload_invalid_file_keeps_the_running_config()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the file becomes invalid after the daemon loaded it.
    let dir = private_dir();
    let config = reloadable_config(dir.path());
    let config_path = write_config(dir.path(), &config)?;
    let shared = shared_with_path(
        FakeClient::default(),
        FakeProbes::up(),
        config.clone(),
        config_path.clone(),
    );
    fs::write(&config_path, "not = [toml")?;
    fs::set_permissions(&config_path, fs::Permissions::from_mode(0o600))?;

    // Act
    let failure = post_reload(State(Arc::clone(&shared)))
        .await
        .expect_err("an invalid file is refused");

    // Assert — a 400, and the running configuration is unchanged.
    assert_eq!(failure.status(), StatusCode::BAD_REQUEST);
    assert!(failure.message().contains("invalid TOML"));
    assert_eq!(shared.config(), config);
    Ok(())
}

#[tokio::test]
async fn control_check_logs_requested_finished_and_summary() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let shared = shared(FakeClient::default(), FakeProbes::up());

    // Act
    let Json(_body) = post_check(State(shared))
        .await
        .expect("a passing cycle is a 200");

    // Assert — the request, the finish and exactly one cycle summary are logged.
    let text = capture.text();
    assert!(
        text.contains("a manual check was requested"),
        "the request is logged: {text}"
    );
    assert!(
        text.contains("the manual check finished"),
        "the finish is logged: {text}"
    );
    assert_eq!(
        text.matches("the cycle finished").count(),
        1,
        "one manual cycle logs one summary: {text}"
    );
    assert!(text.contains("origin=manual"), "manual origin: {text}");
}

#[tokio::test]
async fn control_reboot_logs_accepted() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let shared = shared(FakeClient::default(), FakeProbes::up());

    // Act
    let (status, _body) = post_reboot(State(shared), Ok(Json(RebootRequest { confirm: true })))
        .await
        .expect("an allowed reboot is accepted");

    // Assert — the accepted outcome and the manual reason are logged.
    assert_eq!(status, StatusCode::ACCEPTED);
    let text = capture.text();
    assert!(
        text.contains("the manual reboot was accepted"),
        "the acceptance is logged: {text}"
    );
    assert!(
        text.contains("outcome=accepted"),
        "the accepted outcome: {text}"
    );
    assert!(text.contains("reason=manual"), "the manual reason: {text}");
}

#[tokio::test]
async fn control_reboot_logs_refused_confirm() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let shared = shared(FakeClient::default(), FakeProbes::up());

    // Act
    let failure = post_reboot(State(shared), Ok(Json(RebootRequest { confirm: false })))
        .await
        .expect_err("a reboot without confirm is refused");

    // Assert — a 400 refusal logs the refused outcome and the validation reason.
    assert_eq!(failure.status(), StatusCode::BAD_REQUEST);
    let text = capture.text();
    assert!(
        text.contains("the manual reboot was refused"),
        "the refusal is logged: {text}"
    );
    assert!(
        text.contains("outcome=refused"),
        "the refused outcome: {text}"
    );
    assert!(text.contains("reason=validation"), "the 400 reason: {text}");
}

#[tokio::test]
async fn control_stop_logs_requested() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let shared = shared(FakeClient::default(), FakeProbes::up());

    // Act
    let _body = post_stop(State(shared)).await;

    // Assert
    let text = capture.text();
    assert!(
        text.contains("a stop was requested"),
        "the stop request is logged: {text}"
    );
}

#[tokio::test]
async fn test_reload_logs_field_names_not_values() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a private socket parent and a writable configuration path.
    let (capture, _guard) = capture_logs();
    let dir = private_dir();
    let config = reloadable_config(dir.path());
    let config_path = write_config(dir.path(), &config)?;
    let shared = shared_with_path(
        FakeClient::default(),
        FakeProbes::up(),
        config.clone(),
        config_path,
    );
    let mut updated = config;
    updated.modem.user = "operator-secret".to_owned();
    write_config(dir.path(), &updated)?;

    // Act
    let Json(_body) = post_reload(State(shared))
        .await
        .expect("the file is valid and reloads");

    // Assert — the field name is logged, and no value reaches the log.
    let text = capture.text();
    assert!(
        text.contains("modem.user"),
        "the changed field name is logged: {text}"
    );
    assert!(
        !text.contains("operator-secret"),
        "the changed value must not be logged: {text}"
    );
    Ok(())
}

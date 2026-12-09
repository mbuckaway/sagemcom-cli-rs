// SPDX-License-Identifier: MIT

//! Unit tests for the shared runtime and its published state.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use sagemcom_api::{ApiError, BoxFuture, WanStats, WanStatus};
use serde_json::{Value, json};
use tokio::sync::watch;

use super::{
    CheckReport, CycleOrigin, RebootReason, RebootRecord, Shared, Status, StepError, StepState,
    Steps, WanState, policy_config, rfc3339, status_body, wan_outcome,
};
use crate::client::ModemClient;
use crate::config::DaemonConfig;
use crate::ladder::WanOutcome;
use crate::probes::{LinkStatus, ProbeError, Probes};

/// Record the reboot calls that one fake client saw.
#[derive(Debug, Default)]
struct FakeClient {
    /// Count the reboot calls.
    reboots: Arc<Mutex<u32>>,
}

impl ModemClient for FakeClient {
    fn login(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }

    fn logout(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }

    fn wan_status(&mut self) -> BoxFuture<'_, Result<WanStatus, ApiError>> {
        Box::pin(async { Ok(wan_up()) })
    }

    fn reboot(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            *self
                .reboots
                .lock()
                .expect("the reboot record is not poisoned") += 1;
            Ok(())
        })
    }
}

/// Record the modem hosts that one fake probe set saw.
#[derive(Debug, Clone)]
struct FakeProbes {
    /// Report the link result.
    link: Result<LinkStatus, ProbeError>,
    /// Report the modem result.
    modem: bool,
    /// Report the site result.
    sites: Result<bool, ProbeError>,
    /// Hold the hosts that the modem probe saw, in call order.
    hosts: Arc<Mutex<Vec<String>>>,
}

impl FakeProbes {
    /// Build a probe set whose steps all pass.
    fn up() -> Self {
        Self {
            link: Ok(LinkStatus::Up),
            modem: true,
            sites: Ok(true),
            hosts: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl Probes for FakeProbes {
    fn link(&self, _interface: &str) -> Result<LinkStatus, ProbeError> {
        self.link.clone()
    }

    fn modem<'a>(&'a self, host: &'a str, _port: u16, _timeout: Duration) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.hosts
                .lock()
                .expect("the host record is not poisoned")
                .push(host.to_owned());
            self.modem
        })
    }

    fn sites(
        &self,
        _sites: &[String],
        _timeout: Duration,
    ) -> BoxFuture<'_, Result<bool, ProbeError>> {
        Box::pin(async move { self.sites.clone() })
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

/// Build a valid configuration with a one-second interval.
fn config() -> DaemonConfig {
    let mut config = DaemonConfig::default();
    config.daemon.interval_secs = 1;
    config.modem.host = "192.168.1.1".to_owned();
    config
}

/// Build one shared runtime from a fake client and a fake probe set.
fn shared(client: FakeClient, probes: FakeProbes, config: DaemonConfig) -> Shared {
    let (shutdown, _receiver) = watch::channel(false);
    Shared::new(
        Box::new(client),
        Box::new(probes),
        config,
        PathBuf::new(),
        shutdown,
    )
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
async fn test_shared_cycle_publishes_status() {
    // Arrange
    let shared = shared(FakeClient::default(), FakeProbes::up(), config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;
    let status = shared.status_snapshot();

    // Assert — the run and the snapshot agree, and the first check is stored.
    assert!(!run.relogin);
    assert!(run.report.is_some_and(|report| report.ok));
    let report = status.last_check.expect("a cycle publishes a report");
    assert!(report.ok);
    assert_eq!(
        (
            report.steps.link,
            report.steps.modem,
            report.steps.wan,
            report.steps.sites
        ),
        (StepState::Up, StepState::Ok, StepState::Up, StepState::Ok)
    );
    assert_eq!(status.consecutive_failures, 0);
    assert_eq!(status.last_reboot, None);
    assert_eq!(status.reboots_last_24h, 0);
    assert_eq!(status.cooldown_remaining_secs, 0);
    assert_eq!(status.wan_state, WanState::Up);
    assert_eq!(status.version, env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn test_shared_cycle_lock_blocks_a_second_check() {
    // Arrange
    let shared = shared(FakeClient::default(), FakeProbes::up(), config());
    let lock = shared.cycle_lock();

    // Act
    let first = lock.try_lock().expect("the first check takes the lock");
    let second = lock.try_lock();

    // Assert — a second check cannot start, and the lock frees on release.
    assert!(second.is_err());
    drop(first);
    assert!(lock.try_lock().is_ok());
}

#[tokio::test]
async fn test_shared_cycle_reads_the_config_each_iteration() {
    // Arrange
    let probes = FakeProbes::up();
    let hosts = Arc::clone(&probes.hosts);
    let shared = shared(FakeClient::default(), probes, config());

    // Act — change the configured host between two cycles.
    assert!(
        shared
            .run_cycle(CycleOrigin::Scheduled)
            .await
            .report
            .is_some()
    );
    shared
        .config
        .write()
        .expect("the config lock is not poisoned")
        .modem
        .host = "192.168.1.2".to_owned();
    assert!(
        shared
            .run_cycle(CycleOrigin::Scheduled)
            .await
            .report
            .is_some()
    );

    // Assert — the second cycle used the changed configuration.
    let hosts = hosts.lock().expect("the host record is not poisoned");
    assert_eq!(*hosts, vec!["192.168.1.1", "192.168.1.2"]);
}

#[test]
fn test_step_state_serializes_to_its_literal() {
    // Arrange
    let cases = [
        (StepState::Up, "\"up\""),
        (StepState::Down, "\"down\""),
        (StepState::Ok, "\"ok\""),
        (StepState::Failed, "\"failed\""),
        (StepState::Unknown, "\"unknown\""),
        (StepState::Skipped, "\"skipped\""),
    ];

    // Act and assert — each state keeps its documented literal both ways.
    for (state, literal) in cases {
        assert_eq!(
            serde_json::to_string(&state).expect("a step state serializes"),
            literal
        );
        assert_eq!(
            serde_json::from_str::<StepState>(literal).expect("a step state deserializes"),
            state
        );
    }
}

#[test]
fn test_wan_state_defaults_to_unknown() {
    // Arrange and act
    let state = WanState::default();

    // Assert
    assert_eq!(state, WanState::Unknown);
    assert_eq!(
        serde_json::to_string(&WanState::Down).expect("a WAN state serializes"),
        "\"down\""
    );
}

#[test]
fn test_reboot_reason_serializes_to_its_literal() {
    // Arrange
    let cases = [
        (RebootReason::Threshold, "\"threshold\""),
        (RebootReason::Manual, "\"manual\""),
    ];

    // Act and assert
    for (reason, literal) in cases {
        assert_eq!(
            serde_json::to_string(&reason).expect("a reboot reason serializes"),
            literal
        );
    }
}

#[tokio::test]
async fn test_shared_owner_uid_roundtrip() {
    // Arrange
    let shared = shared(FakeClient::default(), FakeProbes::up(), config());

    // Act and assert — the uid is unset before bind, then stored.
    assert_eq!(shared.owner_uid(), 0);
    shared.set_owner_uid(501);
    assert_eq!(shared.owner_uid(), 501);
}

#[tokio::test(start_paused = true)]
async fn test_shared_status_reports_uptime() {
    // Arrange
    let shared = shared(FakeClient::default(), FakeProbes::up(), config());

    // Act
    tokio::time::advance(Duration::from_secs(5)).await;

    // Assert
    assert_eq!(shared.status_snapshot().uptime_secs, 5);
}

#[test]
fn test_rfc3339_epoch() {
    // Arrange and act
    let text = rfc3339(UNIX_EPOCH);

    // Assert
    assert_eq!(text, "1970-01-01T00:00:00Z");
}

#[test]
fn test_rfc3339_leap_day() {
    // Arrange — 2024-02-29T12:00:00Z, the day after the leap day of a leap year.
    let time = UNIX_EPOCH + Duration::from_secs(1_709_208_000);

    // Act
    let text = rfc3339(time);

    // Assert
    assert_eq!(text, "2024-02-29T12:00:00Z");
}

#[test]
fn test_rfc3339_known_instant() {
    // Arrange — the instant that DESIGN.md §11.2 uses in its example body.
    let time = UNIX_EPOCH + Duration::from_secs(1_796_472_000);

    // Act
    let text = rfc3339(time);

    // Assert
    assert_eq!(text, "2026-12-05T12:00:00Z");
}

#[test]
fn test_rfc3339_clamps_before_epoch() {
    // Arrange — one day before the Unix epoch.
    let time = UNIX_EPOCH - Duration::from_secs(86_400);

    // Act
    let text = rfc3339(time);

    // Assert — an unrepresentable instant clamps to the earliest one.
    assert_eq!(text, "1970-01-01T00:00:00Z");
}

#[test]
fn test_rfc3339_clamps_after_year_9999() {
    // Arrange — the last second of year 9999 and one second after it.
    let last = UNIX_EPOCH + Duration::from_secs(253_402_300_799);
    let after = UNIX_EPOCH + Duration::from_secs(253_402_300_800);

    // Act and assert — both render the latest representable second.
    assert_eq!(rfc3339(last), "9999-12-31T23:59:59Z");
    assert_eq!(rfc3339(after), "9999-12-31T23:59:59Z");
}

#[test]
fn test_status_body_has_every_field() {
    // Arrange — a status with every optional field present.
    let status = Status {
        uptime_secs: 1_234,
        last_check: Some(CheckReport {
            at: UNIX_EPOCH + Duration::from_secs(1_796_472_000),
            ok: true,
            steps: Steps {
                link: StepState::Up,
                modem: StepState::Ok,
                wan: StepState::Up,
                sites: StepState::Ok,
            },
        }),
        consecutive_failures: 2,
        last_reboot: Some(RebootRecord {
            at: UNIX_EPOCH + Duration::from_secs(1_796_468_400),
            reason: RebootReason::Threshold,
        }),
        reboots_last_24h: 1,
        cooldown_remaining_secs: 0,
        wan_state: WanState::Up,
        version: "0.1.0",
    };

    // Act
    let body = status_body(&status);

    // Assert — the whole DESIGN.md §11.2 shape, with no extra field.
    assert_eq!(
        body,
        json!({
            "uptime_secs": 1_234,
            "last_check": {
                "at": "2026-12-05T12:00:00Z",
                "ok": true,
                "steps": {"link": "up", "modem": "ok", "wan": "up", "sites": "ok"},
            },
            "consecutive_failures": 2,
            "last_reboot": {"at": "2026-12-05T11:00:00Z", "reason": "threshold"},
            "reboots_last_24h": 1,
            "cooldown_remaining_secs": 0,
            "wan_state": "up",
            "version": "0.1.0",
        })
    );
}

#[test]
fn test_status_body_before_a_check_has_null_check_and_reboot() {
    // Arrange — the default status has observed nothing yet.
    let status = Status::default();

    // Act
    let body = status_body(&status);

    // Assert — an absent check and an absent reboot are JSON null, not omitted.
    assert!(body.get("last_check").is_some_and(Value::is_null));
    assert!(body.get("last_reboot").is_some_and(Value::is_null));
}

#[test]
fn test_status_body_has_no_secret() {
    // Arrange — the body of a completed cycle with a reboot.
    let status = Status {
        last_check: Some(CheckReport {
            at: UNIX_EPOCH,
            ok: false,
            steps: Steps {
                link: StepState::Up,
                modem: StepState::Failed,
                wan: StepState::Skipped,
                sites: StepState::Skipped,
            },
        }),
        last_reboot: Some(RebootRecord {
            at: UNIX_EPOCH,
            reason: RebootReason::Manual,
        }),
        ..Status::default()
    };

    // Act
    let text = status_body(&status).to_string().to_lowercase();

    // Assert — no credential or session field can appear in the body.
    for forbidden in ["password", "passphrase", "secret", "session", "token"] {
        assert!(!text.contains(forbidden), "the body holds {forbidden}");
    }
}

#[test]
fn test_policy_config_keeps_a_positive_cooldown() {
    // Arrange
    let mut config = config();
    config.daemon.reboot_cooldown_secs = 90;

    // Act
    let policy = policy_config(&config);

    // Assert — the cooldown is the configured value.
    assert_eq!(policy.cooldown, Duration::from_secs(90));
}

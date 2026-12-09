// SPDX-License-Identifier: MIT

//! Unit tests for the shared runtime and its published state.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sagemcom_api::{ApiError, BoxFuture, WanStats, WanStatus};
use tokio::sync::watch;

use super::{RebootReason, Shared, StepError, StepState, WanState, policy_config, wan_outcome};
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
    let run = shared.run_cycle().await;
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
    assert!(shared.run_cycle().await.report.is_some());
    shared
        .config
        .write()
        .expect("the config lock is not poisoned")
        .modem
        .host = "192.168.1.2".to_owned();
    assert!(shared.run_cycle().await.report.is_some());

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
fn test_policy_config_keeps_a_positive_cooldown() {
    // Arrange
    let mut config = config();
    config.daemon.reboot_cooldown_secs = 90;

    // Act
    let policy = policy_config(&config);

    // Assert — the cooldown is the configured value.
    assert_eq!(policy.cooldown, Duration::from_secs(90));
}

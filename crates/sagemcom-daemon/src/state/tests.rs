// SPDX-License-Identifier: MIT

//! Unit tests for the shared runtime and its published state.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use sagemcom_api::{ApiError, BoxFuture, WanStats, WanStatus};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;

use super::{
    CheckReport, CycleOrigin, MAX_SCHEDULED_INTERVAL, RebootReason, RebootRecord, Shared, Status,
    StepError, StepState, Steps, WanState, api_unresponsive, policy_config, rfc3339,
    scheduled_deadline, status_body, wan_outcome, warn_unknown_time_zone, warn_utc_fallback,
    weekly_schedule,
};
use sagemcom_config::Config;

use crate::client::ModemClient;
use crate::ladder::WanOutcome;
use crate::policy::PolicyConfig;
use crate::probes::{LinkStatus, ProbeError, Probes};
use crate::schedule::WeeklySchedule;
use crate::test_util::capture_logs;

/// Select the WAN result that one fake client reports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum WanMode {
    /// Report a WAN status of up.
    #[default]
    Up,
    /// Report an expired session that needs one re-login.
    AuthError,
    /// Report a transport failure that counts one API failure.
    TransportError,
    /// Report a reply that the client could not decode.
    ProtocolError,
    /// Report an unrecognised reply or status.
    UnknownError,
}

/// Record the calls that one fake client saw.
#[derive(Debug, Default)]
struct FakeClient {
    /// Count the reboot calls.
    reboots: Arc<Mutex<u32>>,
    /// Count the WAN calls.
    wan_calls: Arc<Mutex<u32>>,
    /// Report whether a reboot fails.
    fail_reboot: bool,
    /// Select the WAN result, togglable between cycles.
    wan: Arc<Mutex<WanMode>>,
}

impl ModemClient for FakeClient {
    fn login(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }

    fn logout(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }

    fn wan_status(&mut self) -> BoxFuture<'_, Result<WanStatus, ApiError>> {
        let mode = *self
            .wan
            .lock()
            .expect("the WAN mode record is not poisoned");
        let calls = Arc::clone(&self.wan_calls);
        Box::pin(async move {
            *calls.lock().expect("the WAN call record is not poisoned") += 1;
            match mode {
                WanMode::Up => Ok(wan_up()),
                WanMode::AuthError => Err(ApiError::Authentication("expired".to_owned())),
                WanMode::TransportError => Err(ApiError::Connection("refused".to_owned())),
                WanMode::ProtocolError => Err(ApiError::Protocol("undecodable reply".to_owned())),
                WanMode::UnknownError => Err(ApiError::Unknown("unrecognised reply".to_owned())),
            }
        })
    }

    fn reboot(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            *self
                .reboots
                .lock()
                .expect("the reboot record is not poisoned") += 1;
            if self.fail_reboot {
                return Err(ApiError::Connection("refused".to_owned()));
            }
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
fn config() -> Config {
    let mut config = Config::default();
    config.daemon.interval_secs = 1;
    config.modem.host = "192.168.1.1".to_owned();
    config
}

/// Build a valid configuration whose periodic timer is armed.
fn scheduled_config(secs: i64) -> Config {
    let mut config = config();
    config.daemon.scheduled_reboot_secs = secs;
    config
}

/// Build a valid configuration whose weekly timer is armed.
fn weekly_config(weekday: &str, time: &str) -> Config {
    let mut config = config();
    config.daemon.scheduled_reboot_weekday = weekday.to_owned();
    config.daemon.scheduled_reboot_time = time.to_owned();
    config
}

/// Return the UTC instant of one civil date and time.
#[expect(
    clippy::too_many_arguments,
    reason = "the test helper spells one civil instant"
)]
fn instant(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> SystemTime {
    let zoned = TimeZone::UTC
        .to_zoned(date(year, month, day).at(hour, minute, 0, 0))
        .expect("the test instant resolves");
    SystemTime::from(zoned.timestamp())
}

/// Return the next occurrence of one test schedule in the system time zone.
fn next_weekly(weekday: &str, time_value: &str, after: SystemTime) -> SystemTime {
    WeeklySchedule::parse(weekday, time_value)
        .expect("the test schedule is valid")
        .next_after(after, &TimeZone::try_system().unwrap_or(TimeZone::UTC))
}

/// Build a fake client and the handle that reads its reboot count.
fn client() -> (FakeClient, Arc<Mutex<u32>>) {
    let reboots = Arc::new(Mutex::new(0));
    (
        FakeClient {
            reboots: Arc::clone(&reboots),
            wan_calls: Arc::new(Mutex::new(0)),
            fail_reboot: false,
            wan: Arc::new(Mutex::new(WanMode::Up)),
        },
        reboots,
    )
}

/// Build a fake client whose reboot call fails.
fn failing_client() -> (FakeClient, Arc<Mutex<u32>>) {
    let reboots = Arc::new(Mutex::new(0));
    (
        FakeClient {
            reboots: Arc::clone(&reboots),
            wan_calls: Arc::new(Mutex::new(0)),
            fail_reboot: true,
            wan: Arc::new(Mutex::new(WanMode::Up)),
        },
        reboots,
    )
}

/// Build a fake client with an expired session and the handle that repairs it.
fn relogin_client() -> (FakeClient, Arc<Mutex<u32>>, Arc<Mutex<WanMode>>) {
    let reboots = Arc::new(Mutex::new(0));
    let wan = Arc::new(Mutex::new(WanMode::AuthError));
    (
        FakeClient {
            reboots: Arc::clone(&reboots),
            wan_calls: Arc::new(Mutex::new(0)),
            fail_reboot: false,
            wan: Arc::clone(&wan),
        },
        reboots,
        wan,
    )
}

/// Build a fake client whose WAN call always fails in transport.
fn failing_wan_client() -> (FakeClient, Arc<Mutex<u32>>, Arc<Mutex<u32>>) {
    let reboots = Arc::new(Mutex::new(0));
    let wan_calls = Arc::new(Mutex::new(0));
    (
        FakeClient {
            reboots: Arc::clone(&reboots),
            wan_calls: Arc::clone(&wan_calls),
            fail_reboot: false,
            wan: Arc::new(Mutex::new(WanMode::TransportError)),
        },
        reboots,
        wan_calls,
    )
}

/// Build one shared runtime from a fake client and a fake probe set.
fn shared(client: FakeClient, probes: FakeProbes, config: Config) -> Shared {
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
fn test_wan_step_transport_error_is_api_unresponsive() {
    // Arrange — a connection failure behind a live TCP probe means the API
    // stopped answering.
    let result = Err(ApiError::Connection("refused".to_owned()));

    // Act
    let outcome = wan_outcome(result);

    // Assert
    assert_eq!(
        outcome,
        Err(StepError::Transport {
            api_unresponsive: true
        })
    );
}

#[test]
fn test_wan_step_timeout_error_is_api_unresponsive() {
    // Arrange — a request timeout behind a live TCP probe.
    let result = Err(ApiError::Timeout);

    // Act
    let outcome = wan_outcome(result);

    // Assert
    assert_eq!(
        outcome,
        Err(StepError::Transport {
            api_unresponsive: true
        })
    );
}

#[test]
fn test_wan_step_tls_error_is_api_unresponsive() {
    // Arrange — a TLS failure behind a live TCP probe.
    let result = Err(ApiError::Tls("bad certificate".to_owned()));

    // Act
    let outcome = wan_outcome(result);

    // Assert
    assert_eq!(
        outcome,
        Err(StepError::Transport {
            api_unresponsive: true
        })
    );
}

#[test]
fn test_wan_step_protocol_error_is_not_api_unresponsive() {
    // Arrange — the modem answered, but with a reply the client cannot decode.
    let result = Err(ApiError::Protocol("undecodable reply".to_owned()));

    // Act
    let outcome = wan_outcome(result);

    // Assert — the API is responsive, so the stuck counter must not move.
    assert_eq!(
        outcome,
        Err(StepError::Transport {
            api_unresponsive: false
        })
    );
}

#[test]
fn test_wan_step_unknown_error_is_not_api_unresponsive() {
    // Arrange — the modem answered with an unrecognised reply.
    let result = Err(ApiError::Unknown("unrecognised reply".to_owned()));

    // Act
    let outcome = wan_outcome(result);

    // Assert — the API is responsive, so the stuck counter must not move.
    assert_eq!(
        outcome,
        Err(StepError::Transport {
            api_unresponsive: false
        })
    );
}

#[test]
fn test_api_unresponsive_login_timeout_is_transport_class() {
    // Arrange — a login timeout is a transport class for the stuck counter.
    let error = ApiError::LoginTimeout;

    // Act
    let unresponsive = api_unresponsive(&error);

    // Assert
    assert!(unresponsive);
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

#[tokio::test(start_paused = true)]
async fn test_shared_api_failure_below_threshold_does_not_quarantine() {
    // Arrange — a modem whose TCP port answers but whose WAN call fails, with a
    // threshold of two.
    let (client, reboots, wan_calls) = failing_wan_client();
    let mut config = config();
    config.daemon.failure_threshold = 2;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, FakeProbes::up(), config);

    // Act — one failing cycle is below the threshold.
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the failure is counted but the modem is not quarantined.
    assert!(run.report.is_some_and(|report| !report.ok));
    assert_eq!(shared.api_failures(), 1);
    assert_eq!(shared.stuck_until(), None);
    assert_eq!(
        *wan_calls
            .lock()
            .expect("the WAN call record is not poisoned"),
        1
    );
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(shared.status_snapshot().consecutive_failures, 1);
}

#[tokio::test(start_paused = true)]
async fn test_shared_api_failure_at_threshold_marks_stuck_without_reboot() {
    // Arrange — two API failures reach a threshold of two, with the periodic
    // timer armed for a future fire and the weekly timer left unarmed.
    let (client, reboots, _wan_calls) = failing_wan_client();
    let mut config = scheduled_config(60);
    config.daemon.failure_threshold = 2;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    config.daemon.reboot_cooldown_secs = 0;
    config.daemon.scheduled_reboot_weekday = "wed".to_owned();
    config.daemon.scheduled_reboot_time = "08:00".to_owned();
    let shared = shared(client, FakeProbes::up(), config);
    let values = policy_config(&shared.config());
    let start = Instant::now();
    *shared.scheduled_next() = Some(start + Duration::from_secs(600));

    // Act — the second failure crosses the threshold.
    shared
        .count_api_failure(start, &values, CycleOrigin::Scheduled, true)
        .await;
    tokio::time::advance(Duration::from_secs(1)).await;
    shared
        .count_api_failure(Instant::now(), &values, CycleOrigin::Scheduled, true)
        .await;

    // Assert — the modem is stuck for the configured cooldown, no reboot ran,
    // and both timers moved forward.
    assert_eq!(shared.api_failures(), 2);
    assert_eq!(
        shared.stuck_until(),
        Some(start + Duration::from_secs(3_601))
    );
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(
        *shared.scheduled_next(),
        Some(start + Duration::from_secs(61))
    );
    // The stuck declaration arms the weekly slot at the exact next occurrence.
    let weekly_anchor = SystemTime::now();
    assert_eq!(
        *shared.scheduled_weekly_next(),
        Some(next_weekly("wed", "08:00", weekly_anchor))
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_stuck_cycle_skips_without_modem_io() {
    // Arrange — a quarantined modem and a healthy script.
    let (client, reboots, wan_calls) = failing_wan_client();
    let probes = FakeProbes::up();
    let hosts = Arc::clone(&probes.hosts);
    let shared = shared(client, probes, config());
    shared.mark_stuck(Duration::from_secs(3_600), 3);

    // Act — a cycle attempts to run inside the cooldown.
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — no probe and no client call reached the modem.
    assert_eq!(run.report, None);
    assert!(run.aborted);
    assert!(
        hosts
            .lock()
            .expect("the host record is not poisoned")
            .is_empty(),
        "the modem probe must not run while stuck"
    );
    assert_eq!(
        *wan_calls
            .lock()
            .expect("the WAN call record is not poisoned"),
        0
    );
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(shared.status_snapshot().last_check, None);
}

#[tokio::test(start_paused = true)]
async fn test_shared_manual_api_failure_marks_nothing() {
    // Arrange — a threshold of one and an enabled cooldown.
    let (client, reboots, _wan_calls) = failing_wan_client();
    let mut config = config();
    config.daemon.failure_threshold = 1;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, FakeProbes::up(), config);
    let values = policy_config(&shared.config());
    let now = Instant::now();

    // Act — a manual check records the failure.
    shared
        .count_api_failure(now, &values, CycleOrigin::Manual, true)
        .await;

    // Assert — the policy failure is counted, but nothing is quarantined.
    assert_eq!(shared.api_failures(), 0);
    assert_eq!(shared.stuck_until(), None);
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(shared.status_snapshot().consecutive_failures, 1);
}

#[tokio::test(start_paused = true)]
async fn test_shared_stuck_cooldown_zero_keeps_the_reboot_ladder() {
    // Arrange — a zero cooldown disables the quarantine.
    let (client, reboots, _wan_calls) = failing_wan_client();
    let mut config = config();
    config.daemon.failure_threshold = 1;
    config.daemon.stuck_modem_cooldown_secs = 0;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, FakeProbes::up(), config);
    let values = policy_config(&shared.config());
    let now = Instant::now();

    // Act — the first failure reaches the threshold.
    shared
        .count_api_failure(now, &values, CycleOrigin::Scheduled, true)
        .await;

    // Assert — the pre-existing ladder still reboots, with no quarantine.
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    assert_eq!(shared.stuck_until(), None);
    assert_eq!(shared.api_failures(), 1);
}

#[tokio::test(start_paused = true)]
async fn test_shared_api_failure_ignores_a_prior_modem_down_failure() {
    // Arrange — a threshold of three; one cycle found the modem down, which
    // counts a policy failure but not an API failure.
    let (client, _reboots, _wan_calls) = failing_wan_client();
    let mut config = config();
    config.daemon.failure_threshold = 3;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    config.daemon.reboot_cooldown_secs = 0;
    config.daemon.max_reboots_per_run = 0;
    let shared = shared(client, FakeProbes::up(), config);
    let values = policy_config(&shared.config());
    let now = Instant::now();
    shared
        .count_failure(now, &values, CycleOrigin::Scheduled)
        .await;

    // Act — two API failures leave the dedicated count one below the threshold.
    shared
        .count_api_failure(now, &values, CycleOrigin::Scheduled, true)
        .await;
    shared
        .count_api_failure(now, &values, CycleOrigin::Scheduled, true)
        .await;

    // Assert — the policy count reached three, but the API count did not, so
    // the modem is not quarantined.
    assert_eq!(shared.status_snapshot().consecutive_failures, 3);
    assert_eq!(shared.api_failures(), 2);
    assert_eq!(shared.stuck_until(), None);
}

#[tokio::test(start_paused = true)]
async fn test_shared_api_failure_ignores_a_prior_manual_failure() {
    // Arrange — a threshold of three and one manual API failure, which records
    // the policy failure but never the stuck counter.
    let (client, _reboots, _wan_calls) = failing_wan_client();
    let mut config = config();
    config.daemon.failure_threshold = 3;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    config.daemon.reboot_cooldown_secs = 0;
    config.daemon.max_reboots_per_run = 0;
    let shared = shared(client, FakeProbes::up(), config);
    let values = policy_config(&shared.config());
    let now = Instant::now();
    shared
        .count_api_failure(now, &values, CycleOrigin::Manual, true)
        .await;

    // Act — two scheduled API failures leave the dedicated count at two.
    shared
        .count_api_failure(now, &values, CycleOrigin::Scheduled, true)
        .await;
    shared
        .count_api_failure(now, &values, CycleOrigin::Scheduled, true)
        .await;

    // Assert — the policy count reached three, but the API count did not.
    assert_eq!(shared.status_snapshot().consecutive_failures, 3);
    assert_eq!(shared.api_failures(), 2);
    assert_eq!(shared.stuck_until(), None);
}

#[tokio::test(start_paused = true)]
async fn test_shared_api_failure_exactly_at_the_api_threshold_quarantines() {
    // Arrange — a threshold of three and a six-hour cooldown.
    let (client, reboots, _wan_calls) = failing_wan_client();
    let mut config = config();
    config.daemon.failure_threshold = 3;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, FakeProbes::up(), config);
    let values = policy_config(&shared.config());
    let start = Instant::now();

    // Act — exactly three API failures reach the threshold.
    shared
        .count_api_failure(start, &values, CycleOrigin::Scheduled, true)
        .await;
    shared
        .count_api_failure(start, &values, CycleOrigin::Scheduled, true)
        .await;
    shared
        .count_api_failure(start, &values, CycleOrigin::Scheduled, true)
        .await;

    // Assert — the third failure quarantines the modem without a reboot.
    assert_eq!(shared.api_failures(), 3);
    assert_eq!(
        shared.stuck_until(),
        Some(start + Duration::from_secs(3_600))
    );
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_protocol_wan_failure_does_not_quarantine() {
    // Arrange — a threshold of one and a modem whose WAN reply cannot be decoded.
    let (client, reboots) = client();
    *client
        .wan
        .lock()
        .expect("the WAN mode record is not poisoned") = WanMode::ProtocolError;
    let mut config = config();
    config.daemon.failure_threshold = 1;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, FakeProbes::up(), config);

    // Act — one cycle records the WAN protocol failure.
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the API answered, so the stuck counter stays at zero and the
    // pre-existing ladder decides.
    assert!(run.report.is_some_and(|report| !report.ok));
    assert_eq!(shared.api_failures(), 0);
    assert_eq!(shared.stuck_until(), None);
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_unknown_wan_failure_does_not_quarantine() {
    // Arrange — a threshold of one and a modem with an unrecognised WAN reply.
    let (client, reboots) = client();
    *client
        .wan
        .lock()
        .expect("the WAN mode record is not poisoned") = WanMode::UnknownError;
    let mut config = config();
    config.daemon.failure_threshold = 1;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, FakeProbes::up(), config);

    // Act — one cycle records the WAN unknown failure.
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the API answered, so the stuck counter stays at zero.
    assert!(run.report.is_some_and(|report| !report.ok));
    assert_eq!(shared.api_failures(), 0);
    assert_eq!(shared.stuck_until(), None);
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_wan_success_resets_the_api_failure_count() {
    // Arrange — a threshold of two and a site probe that fails, so only the WAN
    // read can decide whether the API failure count resets.
    let (client, _reboots, wan) = relogin_client();
    *wan.lock().expect("the WAN mode record is not poisoned") = WanMode::TransportError;
    let mut probes = FakeProbes::up();
    probes.sites = Ok(false);
    let mut config = config();
    config.daemon.failure_threshold = 2;
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, probes, config);

    // Act — a failing WAN read, then a good one, then a failing one again.
    let _ = shared.run_cycle(CycleOrigin::Scheduled).await;
    *wan.lock().expect("the WAN mode record is not poisoned") = WanMode::Up;
    let _ = shared.run_cycle(CycleOrigin::Scheduled).await;
    *wan.lock().expect("the WAN mode record is not poisoned") = WanMode::TransportError;
    let _ = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the good WAN read reset the count, so the last failure is the
    // first of a new run rather than the second of the old one.
    assert_eq!(shared.api_failures(), 1);
    assert_eq!(shared.stuck_until(), None);
}

#[tokio::test(start_paused = true)]
async fn test_shared_replace_config_zero_cooldown_clears_stuck() {
    // Arrange — a quarantined modem and a live patch that disables the
    // quarantine.
    let mut config = config();
    config.daemon.stuck_modem_cooldown_secs = 3_600;
    let shared = shared(FakeClient::default(), FakeProbes::up(), config);
    shared.mark_stuck(Duration::from_secs(3_600), 3);
    assert!(shared.is_stuck());

    // Act — the operator's off switch arrives through the live configuration.
    let mut updated = shared.config();
    updated.daemon.stuck_modem_cooldown_secs = 0;
    shared.replace_config(updated);

    // Assert — the quarantine ends without a restart.
    assert_eq!(shared.stuck_until(), None);
    assert!(!shared.is_stuck());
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
        (RebootReason::Scheduled, "\"scheduled\""),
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

#[tokio::test(start_paused = true)]
async fn test_shared_scheduled_first_call_sets_deadline_without_io() {
    // Arrange
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), scheduled_config(10));
    let policy = policy_config(&shared.config());
    let now = Instant::now();

    // Act
    shared.maybe_scheduled_reboot(now, &policy).await;

    // Assert — the first scheduled cycle only arms the timer.
    assert_eq!(
        *shared.scheduled_next(),
        Some(now + Duration::from_secs(10))
    );
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_scheduled_fires_once_when_due() {
    // Arrange
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), scheduled_config(10));
    let policy = policy_config(&shared.config());
    let start = Instant::now();

    // Act — arm, fire when due, then poll one second later.
    shared.maybe_scheduled_reboot(start, &policy).await;
    shared
        .maybe_scheduled_reboot(start + Duration::from_secs(10), &policy)
        .await;
    shared
        .maybe_scheduled_reboot(start + Duration::from_secs(11), &policy)
        .await;

    // Assert — exactly one reboot, and the slot moved one interval on.
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    assert_eq!(
        *shared.scheduled_next(),
        Some(start + Duration::from_secs(20))
    );
    assert_eq!(
        shared
            .status_snapshot()
            .last_reboot
            .map(|record| record.reason),
        Some(RebootReason::Scheduled)
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_scheduled_disabled_clears_slot() {
    // Arrange — a disabled timer with a stale slot.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), scheduled_config(0));
    let policy = policy_config(&shared.config());
    let now = Instant::now();
    *shared.scheduled_next() = Some(now);

    // Act
    shared.maybe_scheduled_reboot(now, &policy).await;

    // Assert — the slot is cleared and no reboot is sent.
    assert_eq!(*shared.scheduled_next(), None);
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_scheduled_refused_at_cap() {
    // Arrange — twelve reboots fill the rolling cap while a slot is due.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), scheduled_config(10));
    let policy = policy_config(&shared.config());
    let start = Instant::now();
    (0..12).for_each(|index| {
        shared
            .policy()
            .record_reboot(start + Duration::from_secs(index), &policy);
    });
    *shared.scheduled_next() = Some(start);

    // Act
    shared
        .maybe_scheduled_reboot(start + Duration::from_secs(12), &policy)
        .await;

    // Assert — the cap refuses the reboot but the slot still advances.
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(
        *shared.scheduled_next(),
        Some(start + Duration::from_secs(22))
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_cycle_scheduled_fires_timer_after_steps() {
    // Arrange — a healthy cycle with a due slot.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), scheduled_config(1));
    let armed = Instant::now();
    *shared.scheduled_next() = Some(armed);

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the timer fires once after the successful steps.
    assert!(run.report.is_some_and(|report| report.ok));
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    assert_eq!(
        *shared.scheduled_next(),
        Some(armed + Duration::from_secs(1))
    );
    assert_eq!(
        shared
            .status_snapshot()
            .last_reboot
            .map(|record| record.reason),
        Some(RebootReason::Scheduled)
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_cycle_scheduled_skips_timer_after_threshold_reboot() {
    // Arrange — a modem-down cycle reboots at the threshold while a slot is due.
    let (client, reboots) = client();
    let probes = FakeProbes {
        link: Ok(LinkStatus::Up),
        modem: false,
        sites: Ok(true),
        hosts: Arc::new(Mutex::new(Vec::new())),
    };
    let mut config = scheduled_config(1);
    config.daemon.failure_threshold = 1;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, probes, config);
    let armed = Instant::now();
    *shared.scheduled_next() = Some(armed);

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — one threshold reboot, and the timer only advances the slot.
    assert!(run.report.is_some_and(|report| !report.ok));
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    assert_eq!(
        *shared.scheduled_next(),
        Some(armed + Duration::from_secs(1))
    );
    assert_eq!(
        shared
            .status_snapshot()
            .last_reboot
            .map(|record| record.reason),
        Some(RebootReason::Threshold)
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_cycle_manual_never_fires_scheduled() {
    // Arrange — a manual cycle with a due slot.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), scheduled_config(1));
    let armed = Instant::now();
    *shared.scheduled_next() = Some(armed);

    // Act
    let run = shared.run_cycle(CycleOrigin::Manual).await;

    // Assert — the timer belongs to the scheduled loop only.
    assert!(run.report.is_some_and(|report| report.ok));
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(*shared.scheduled_next(), Some(armed));
}

#[tokio::test(start_paused = true)]
async fn test_shared_cycle_scheduled_disabled_clears_slot_after_threshold() {
    // Arrange — a disabled timer with a threshold reboot in the scheduled cycle.
    let (client, reboots) = client();
    let probes = FakeProbes {
        link: Ok(LinkStatus::Up),
        modem: false,
        sites: Ok(true),
        hosts: Arc::new(Mutex::new(Vec::new())),
    };
    let mut config = scheduled_config(0);
    config.daemon.failure_threshold = 1;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, probes, config);
    let armed = Instant::now();
    *shared.scheduled_next() = Some(armed);

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the threshold reboot still clears a disabled timer.
    assert!(run.report.is_some_and(|report| !report.ok));
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    assert_eq!(*shared.scheduled_next(), None);
}

#[tokio::test(start_paused = true)]
async fn test_shared_scheduled_reboot_failure_is_not_retried() {
    // Arrange — a due timer whose reboot call fails.
    let (client, reboots) = failing_client();
    let shared = shared(client, FakeProbes::up(), scheduled_config(10));
    let policy = policy_config(&shared.config());
    let start = Instant::now();
    shared.maybe_scheduled_reboot(start, &policy).await;

    // Act — the due timer makes one failed attempt.
    shared
        .maybe_scheduled_reboot(start + Duration::from_secs(10), &policy)
        .await;

    // Assert — the attempt is recorded and the slot still advances.
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    assert_eq!(
        *shared.scheduled_next(),
        Some(start + Duration::from_secs(20))
    );
    assert_eq!(
        shared
            .status_snapshot()
            .last_reboot
            .map(|record| record.reason),
        Some(RebootReason::Scheduled)
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_replace_config_rearms_the_scheduled_timer() {
    // Arrange — a far deadline armed under a 30-day interval.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), scheduled_config(2_592_000));
    let armed = Instant::now() + Duration::from_secs(2_592_000);
    *shared.scheduled_next() = Some(armed);

    // Act — a live update that shortens the interval to one second.
    shared.replace_config(scheduled_config(1));

    // Assert — the stale far deadline is cleared.
    assert_eq!(*shared.scheduled_next(), None);

    // Act — the next scheduled cycle re-arms one short interval ahead.
    let rearm_now = Instant::now();
    let first = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the re-armed timer did not fire on the same cycle.
    assert!(first.report.is_some_and(|report| report.ok));
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(
        *shared.scheduled_next(),
        Some(rearm_now + Duration::from_secs(1))
    );

    // Act — one short interval later the scheduled cycle is due.
    tokio::time::advance(Duration::from_secs(1)).await;
    let second = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the short timer fires, so the update took effect.
    assert!(second.report.is_some_and(|report| report.ok));
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    assert_eq!(
        shared
            .status_snapshot()
            .last_reboot
            .map(|record| record.reason),
        Some(RebootReason::Scheduled)
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_replace_config_keeps_the_timer_when_the_interval_is_unchanged() {
    // Arrange — a deadline armed under a ten-second interval.
    let shared = shared(
        FakeClient::default(),
        FakeProbes::up(),
        scheduled_config(10),
    );
    let armed = Instant::now();
    *shared.scheduled_next() = Some(armed);

    // Act — a live update that keeps the scheduled interval.
    shared.replace_config(scheduled_config(10));

    // Assert — the deadline is untouched.
    assert_eq!(*shared.scheduled_next(), Some(armed));
}

#[tokio::test(start_paused = true)]
async fn test_scheduled_deadline_huge_interval_falls_back_to_thirty_days() {
    // Arrange — an interval that no `Instant` can hold.
    let now = Instant::now();

    // Act
    let deadline = scheduled_deadline(now, i64::MAX);

    // Assert — the deadline is the bounded fallback, not now.
    assert_eq!(deadline, now + MAX_SCHEDULED_INTERVAL);
}

#[tokio::test(start_paused = true)]
async fn test_shared_cycle_scheduled_relogin_skips_the_timer_until_the_next_cycle() {
    // Arrange — a due slot and an expired session on the WAN call.
    let (client, reboots, wan) = relogin_client();
    let shared = shared(client, FakeProbes::up(), scheduled_config(10));
    let armed = Instant::now();
    *shared.scheduled_next() = Some(armed);

    // Act — the scheduled cycle needs one re-login.
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — no reboot, no record, and the due slot is left for later.
    assert!(run.relogin);
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(shared.status_snapshot().last_reboot, None);
    assert_eq!(*shared.scheduled_next(), Some(armed));

    // Arrange — the re-login repaired the session.
    *wan.lock().expect("the WAN mode record is not poisoned") = WanMode::Up;

    // Act — the next scheduled cycle is healthy.
    let next = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the timer that the relogin cycle skipped fires now.
    assert!(next.report.is_some_and(|report| report.ok));
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    assert_eq!(
        shared
            .status_snapshot()
            .last_reboot
            .map(|record| record.reason),
        Some(RebootReason::Scheduled)
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_defer_scheduled_reboot_disabled_clears_slot() {
    // Arrange — a disabled timer with a stale slot.
    let shared = shared(FakeClient::default(), FakeProbes::up(), scheduled_config(0));
    let now = Instant::now();
    *shared.scheduled_next() = Some(now);
    *shared.scheduled_weekly_next() = Some(SystemTime::now());

    // Act
    shared.defer_scheduled_reboot(now);

    // Assert — a disabled timer has no deadline, and the weekly timer is off.
    assert_eq!(*shared.scheduled_next(), None);
    assert_eq!(*shared.scheduled_weekly_next(), None);
}

#[tokio::test(start_paused = true)]
async fn test_shared_cycle_link_down_still_fires_the_scheduled_timer() {
    // Arrange — a down link and a due slot.
    let (client, reboots) = client();
    let probes = FakeProbes {
        link: Ok(LinkStatus::Down),
        modem: true,
        sites: Ok(true),
        hosts: Arc::new(Mutex::new(Vec::new())),
    };
    let shared = shared(client, probes, scheduled_config(1));
    let armed = Instant::now();
    *shared.scheduled_next() = Some(armed);

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the timer is independent of the ladder and fires.
    assert!(run.report.is_some_and(|report| !report.ok));
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    assert_eq!(
        *shared.scheduled_next(),
        Some(armed + Duration::from_secs(1))
    );
    assert_eq!(
        shared
            .status_snapshot()
            .last_reboot
            .map(|record| record.reason),
        Some(RebootReason::Scheduled)
    );
}

#[tokio::test]
async fn test_shared_cycle_scheduled_success_logs_one_summary() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let shared = shared(FakeClient::default(), FakeProbes::up(), config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — exactly one summary line, with the success outcome and origin.
    assert!(run.report.is_some_and(|report| report.ok));
    let text = capture.text();
    assert_eq!(
        text.matches("the cycle finished").count(),
        1,
        "one cycle must log one summary: {text}"
    );
    assert!(text.contains("outcome=success"), "success outcome: {text}");
    assert!(
        text.contains("origin=scheduled"),
        "scheduled origin: {text}"
    );
}

#[tokio::test]
async fn test_shared_cycle_scheduled_failure_logs_one_summary() {
    // Arrange — every step runs, but the site step fails.
    let (capture, _guard) = capture_logs();
    let probes = FakeProbes {
        sites: Ok(false),
        ..FakeProbes::up()
    };
    let shared = shared(FakeClient::default(), probes, config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — one summary line names the failure and the counted failure.
    assert!(run.report.is_some_and(|report| !report.ok));
    let text = capture.text();
    assert_eq!(
        text.matches("the cycle finished").count(),
        1,
        "one cycle must log one summary: {text}"
    );
    assert!(text.contains("outcome=failure"), "failure outcome: {text}");
    assert!(
        text.contains("failures=1"),
        "the failure is counted: {text}"
    );
}

#[tokio::test]
async fn test_shared_cycle_manual_logs_summary() {
    // Arrange
    let (capture, _guard) = capture_logs();
    let shared = shared(FakeClient::default(), FakeProbes::up(), config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Manual).await;

    // Assert — the manual cycle logs the same single summary with its origin.
    assert!(run.report.is_some_and(|report| report.ok));
    let text = capture.text();
    assert_eq!(
        text.matches("the cycle finished").count(),
        1,
        "one cycle must log one summary: {text}"
    );
    assert!(text.contains("outcome=success"), "success outcome: {text}");
    assert!(text.contains("origin=manual"), "manual origin: {text}");
}

#[tokio::test]
async fn test_shared_cycle_link_down_logs_skip_outcome() {
    // Arrange — a down link stops the cycle before any probe counts.
    let (capture, _guard) = capture_logs();
    let probes = FakeProbes {
        link: Ok(LinkStatus::Down),
        ..FakeProbes::up()
    };
    let shared = shared(FakeClient::default(), probes, config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — a skipped cycle is not a counted failure.
    assert!(run.report.is_some_and(|report| !report.ok));
    let text = capture.text();
    assert!(text.contains("outcome=skip"), "skip outcome: {text}");
    assert!(text.contains("failures=0"), "no failure is counted: {text}");
}

#[tokio::test]
async fn test_shared_cycle_relogin_logs_request() {
    // Arrange — an expired session on the WAN call.
    let (capture, _guard) = capture_logs();
    let (client, _reboots, _wan) = relogin_client();
    let shared = shared(client, FakeProbes::up(), config());

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the summary names the skip and a re-login request is logged.
    assert!(run.relogin);
    let text = capture.text();
    assert!(
        text.contains("a re-login was requested"),
        "the re-login must be logged: {text}"
    );
    assert!(text.contains("outcome=skip"), "skip outcome: {text}");
}

#[tokio::test(start_paused = true)]
async fn test_shared_scheduled_reboot_logs_before_and_after() {
    // Arrange — a timer that fires on the second scheduled poll.
    let (capture, _guard) = capture_logs();
    let (client, _reboots) = client();
    let shared = shared(client, FakeProbes::up(), scheduled_config(10));
    let policy = policy_config(&shared.config());
    let start = Instant::now();
    shared.maybe_scheduled_reboot(start, &policy).await;

    // Act
    shared
        .maybe_scheduled_reboot(start + Duration::from_secs(10), &policy)
        .await;

    // Assert — one line before the call names the reason and count, one after
    // names the outcome.
    let text = capture.text();
    assert!(
        text.contains("reason=scheduled"),
        "the scheduled reason is logged: {text}"
    );
    assert!(text.contains("reboots=1"), "the reboot count: {text}");
    assert!(
        text.contains("the reboot request finished"),
        "the end of the reboot is logged: {text}"
    );
    assert!(text.contains("outcome=ok"), "the outcome is logged: {text}");
}

#[tokio::test(start_paused = true)]
async fn test_shared_weekly_reboot_logs_before_and_after() {
    // Arrange — a due weekly slot.
    let (capture, _guard) = capture_logs();
    let (client, _reboots) = client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let at = instant(2024, 3, 6, 12, 0);
    *shared.scheduled_weekly_next() = Some(at);
    let policy = policy_config(&shared.config());

    // Act
    shared.maybe_weekly_reboot(at, &policy).await;

    // Assert — the before-line names the reason and the reboot count, and the
    // after-line names the outcome.
    let text = capture.text();
    assert!(text.contains("reason=weekly"), "weekly reason: {text}");
    assert!(text.contains("reboots=1"), "the reboot count: {text}");
    assert!(
        text.contains("the reboot request finished"),
        "the end of the reboot is logged: {text}"
    );
    assert!(text.contains("outcome=ok"), "the outcome is logged: {text}");
}

#[tokio::test(start_paused = true)]
async fn test_shared_threshold_reboot_logs_before_and_after() {
    // Arrange — a dead modem and a threshold of one.
    let (capture, _guard) = capture_logs();
    let (client, _reboots) = client();
    let probes = FakeProbes {
        modem: false,
        ..FakeProbes::up()
    };
    let mut config = config();
    config.daemon.failure_threshold = 1;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, probes, config);

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — the threshold reboot logs its reason and its ok outcome.
    assert!(run.report.is_some_and(|report| !report.ok));
    let text = capture.text();
    assert!(
        text.contains("reason=threshold"),
        "the threshold reason is logged: {text}"
    );
    assert!(text.contains("outcome=ok"), "the outcome is logged: {text}");
}

#[tokio::test(start_paused = true)]
async fn test_shared_threshold_reboot_failure_logs_failed_outcome() {
    // Arrange — a dead modem with a reboot call that fails.
    let (capture, _guard) = capture_logs();
    let (client, _reboots) = failing_client();
    let probes = FakeProbes {
        modem: false,
        ..FakeProbes::up()
    };
    let mut config = config();
    config.daemon.failure_threshold = 1;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, probes, config);

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — a failed reboot call is logged with the failed outcome.
    assert!(run.report.is_some_and(|report| !report.ok));
    let text = capture.text();
    assert!(
        text.contains("reason=threshold"),
        "the threshold reason is logged: {text}"
    );
    assert!(
        text.contains("outcome=failed"),
        "the failed outcome is logged: {text}"
    );
}

#[tokio::test]
async fn test_shared_weekly_first_call_arms_without_io() {
    // Arrange — a weekly schedule and no armed slot.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let at = instant(2024, 3, 6, 12, 0);
    let policy = policy_config(&shared.config());

    // Act
    shared.maybe_weekly_reboot(at, &policy).await;

    // Assert — the slot waits for the next Wednesday 08:00 and no I/O ran.
    assert_eq!(
        *shared.scheduled_weekly_next(),
        Some(next_weekly("wed", "08:00", at))
    );
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
}

#[tokio::test]
async fn test_shared_weekly_due_fires_once_and_advances() {
    // Arrange — a due weekly slot.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let at = instant(2024, 3, 6, 12, 0);
    *shared.scheduled_weekly_next() = Some(at);
    let policy = policy_config(&shared.config());

    // Act
    shared.maybe_weekly_reboot(at, &policy).await;

    // Assert — one reboot and the slot moved to the next occurrence.
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    assert_eq!(
        *shared.scheduled_weekly_next(),
        Some(next_weekly("wed", "08:00", at))
    );
}

#[tokio::test]
async fn test_shared_weekly_refused_at_cap() {
    // Arrange — a due slot and a cap of zero.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let at = instant(2024, 3, 6, 12, 0);
    *shared.scheduled_weekly_next() = Some(at);
    let mut policy = policy_config(&shared.config());
    policy.max_reboots = 0;

    // Act
    shared.maybe_weekly_reboot(at, &policy).await;

    // Assert — the cap refuses the reboot and the slot still advanced.
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(
        *shared.scheduled_weekly_next(),
        Some(next_weekly("wed", "08:00", at))
    );
}

#[tokio::test]
async fn test_shared_weekly_disabled_clears_slot() {
    // Arrange — no weekly keys and an armed slot.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), config());
    let at = instant(2024, 3, 6, 12, 0);
    *shared.scheduled_weekly_next() = Some(at);
    let policy: PolicyConfig = policy_config(&shared.config());

    // Act
    shared.maybe_weekly_reboot(at, &policy).await;

    // Assert — the slot is cleared and no I/O ran.
    assert_eq!(*shared.scheduled_weekly_next(), None);
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
}

#[tokio::test]
async fn test_shared_weekly_before_the_slot_does_nothing() {
    // Arrange — a slot that is still one hour away.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let at = instant(2024, 3, 6, 12, 0);
    let due = at + Duration::from_secs(3_600);
    *shared.scheduled_weekly_next() = Some(due);
    let policy = policy_config(&shared.config());

    // Act
    shared.maybe_weekly_reboot(at, &policy).await;

    // Assert — the slot is untouched and no I/O ran.
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(*shared.scheduled_weekly_next(), Some(due));
}

#[tokio::test]
async fn test_shared_weekly_reboot_failure_is_not_retried() {
    // Arrange — a due slot and a reboot call that fails.
    let (client, reboots) = failing_client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let at = instant(2024, 3, 6, 12, 0);
    *shared.scheduled_weekly_next() = Some(at);
    let policy = policy_config(&shared.config());

    // Act
    shared.maybe_weekly_reboot(at, &policy).await;

    // Assert — one call, a recorded attempt, and the next occurrence armed.
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    let status = shared.status_snapshot();
    assert_eq!(
        status.last_reboot.as_ref().map(|record| record.reason),
        Some(RebootReason::Scheduled)
    );
    assert_eq!(
        *shared.scheduled_weekly_next(),
        Some(next_weekly("wed", "08:00", at))
    );
}

#[tokio::test]
async fn test_shared_weekly_invalid_schedule_clears_slot() {
    // Arrange — a directly built config whose weekly pair does not parse.
    let (client, reboots) = client();
    let mut config = config();
    config.daemon.scheduled_reboot_weekday = "someday".to_owned();
    config.daemon.scheduled_reboot_time = "99:99".to_owned();
    let shared = shared(client, FakeProbes::up(), config);
    let at = instant(2024, 3, 6, 12, 0);
    *shared.scheduled_weekly_next() = Some(at);
    let policy = policy_config(&shared.config());

    // Act
    shared.maybe_weekly_reboot(at, &policy).await;

    // Assert — the bad pair disables the timer and no I/O ran.
    assert_eq!(*shared.scheduled_weekly_next(), None);
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
}

#[tokio::test]
async fn test_shared_weekly_unrepresentable_next_clears_slot() {
    // Arrange — a due slot at the last instant the calendar can represent.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let now = SystemTime::from(Timestamp::MAX);
    *shared.scheduled_weekly_next() = Some(now);
    let policy = policy_config(&shared.config());

    // Act
    shared.maybe_weekly_reboot(now, &policy).await;

    // Assert — a next occurrence that is not after `now` clears the slot and
    // fires nothing, so the slot can never fire every cycle.
    assert_eq!(*shared.scheduled_weekly_next(), None);
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
}

#[tokio::test]
async fn test_shared_cycle_weekly_skips_after_a_threshold_reboot() {
    // Arrange — a dead modem, a threshold of one and a due weekly slot.
    let (client, reboots) = client();
    let probes = FakeProbes {
        modem: false,
        ..FakeProbes::up()
    };
    let mut config = weekly_config("wed", "08:00");
    config.daemon.failure_threshold = 1;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, probes, config);
    *shared.scheduled_weekly_next() = Some(instant(2024, 3, 6, 12, 0));

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — only the threshold reboot ran; the weekly timer did not.
    assert!(run.report.is_some_and(|report| !report.ok));
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
}

#[tokio::test(start_paused = true)]
async fn test_shared_cycle_scheduled_fires_a_due_weekly_slot() {
    // Arrange — a healthy modem and a weekly slot that is already past.
    let (client, reboots) = client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let before = SystemTime::now();
    let past = before - Duration::from_secs(3_600);
    *shared.scheduled_weekly_next() = Some(past);

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — one weekly reboot ran and the slot moved into the future.
    assert!(run.report.is_some_and(|report| report.ok));
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        1
    );
    let armed = shared
        .scheduled_weekly_next()
        .expect("the weekly timer is re-armed");
    assert!(armed > before, "the slot advanced past the test start");
    assert_eq!(
        shared
            .status_snapshot()
            .last_reboot
            .map(|record| record.reason),
        Some(RebootReason::Scheduled)
    );
}

#[tokio::test]
async fn test_shared_cycle_manual_never_fires_weekly() {
    // Arrange — a dead modem and a due weekly slot.
    let (client, reboots) = client();
    let probes = FakeProbes {
        modem: false,
        ..FakeProbes::up()
    };
    let mut config = weekly_config("wed", "08:00");
    config.daemon.failure_threshold = 1;
    config.daemon.reboot_cooldown_secs = 0;
    let shared = shared(client, probes, config);
    let due = instant(2024, 3, 6, 12, 0);
    *shared.scheduled_weekly_next() = Some(due);

    // Act
    let run = shared.run_cycle(CycleOrigin::Manual).await;

    // Assert — a manual cycle never fires the weekly timer and leaves it due.
    assert!(run.report.is_some_and(|report| !report.ok));
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(*shared.scheduled_weekly_next(), Some(due));
}

#[tokio::test]
async fn test_shared_cycle_relogin_skips_weekly() {
    // Arrange — an expired session and a due weekly slot.
    let (client, reboots, _wan) = relogin_client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let due = instant(2024, 3, 6, 12, 0);
    *shared.scheduled_weekly_next() = Some(due);

    // Act
    let run = shared.run_cycle(CycleOrigin::Scheduled).await;

    // Assert — a re-login skips the weekly timer and leaves the slot due.
    assert!(run.relogin);
    assert_eq!(
        *reboots.lock().expect("the reboot record is not poisoned"),
        0
    );
    assert_eq!(*shared.scheduled_weekly_next(), Some(due));
}

#[tokio::test]
async fn test_shared_replace_config_rearms_the_weekly_timer() {
    // Arrange — one armed weekly timer.
    let (client, _reboots) = client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let at = instant(2024, 3, 6, 12, 0);
    let policy = policy_config(&shared.config());
    shared.maybe_weekly_reboot(at, &policy).await;

    // Act — the weekday and the time both move.
    shared.replace_config(weekly_config("sat", "09:00"));

    // Assert — the armed slot is cleared, then the next call arms Saturday.
    assert_eq!(*shared.scheduled_weekly_next(), None);
    let policy = policy_config(&shared.config());
    shared.maybe_weekly_reboot(at, &policy).await;
    assert_eq!(
        *shared.scheduled_weekly_next(),
        Some(next_weekly("sat", "09:00", at))
    );
}

#[tokio::test]
async fn test_shared_replace_config_rearms_when_only_the_time_changes() {
    // Arrange — one armed weekly timer.
    let (client, _reboots) = client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let at = instant(2024, 3, 6, 12, 0);
    let policy = policy_config(&shared.config());
    shared.maybe_weekly_reboot(at, &policy).await;

    // Act — only the time moves.
    shared.replace_config(weekly_config("wed", "09:00"));

    // Assert — the armed slot is cleared.
    assert_eq!(*shared.scheduled_weekly_next(), None);
}

#[tokio::test]
async fn test_shared_replace_config_keeps_the_weekly_timer_when_unchanged() {
    // Arrange — one armed weekly timer.
    let (client, _reboots) = client();
    let shared = shared(client, FakeProbes::up(), weekly_config("wed", "08:00"));
    let at = instant(2024, 3, 6, 12, 0);
    let policy = policy_config(&shared.config());
    shared.maybe_weekly_reboot(at, &policy).await;
    let armed = *shared.scheduled_weekly_next();

    // Act — the weekly schedule does not move.
    shared.replace_config(weekly_config("wed", "08:00"));

    // Assert — the armed slot is kept.
    assert_eq!(*shared.scheduled_weekly_next(), armed);
}

#[test]
fn test_warn_utc_fallback_logs_once() {
    // Arrange — one capturing subscriber and one warning slot.
    let (capture, _guard) = capture_logs();
    let warned = AtomicBool::new(false);

    // Act — the fallback runs twice.
    warn_utc_fallback(&warned, "no system time zone");
    warn_utc_fallback(&warned, "no system time zone");

    // Assert — the operator sees one warning, not one per schedule read.
    let text = capture.text();
    assert_eq!(
        text.matches("falling back to UTC").count(),
        1,
        "the fallback warning must be logged once: {text}"
    );
}

#[test]
fn test_weekly_schedule_fixed_zone_shifts_the_occurrence() {
    // Arrange — a fixed zone that differs from UTC at the sampled instant.
    let mut config = weekly_config("wed", "08:00");
    config.daemon.schedule_timezone = "America/New_York".to_owned();
    let at = instant(2024, 3, 7, 12, 0);
    let new_york =
        TimeZone::get("America/New_York").expect("the tz database holds America/New_York");

    // Act
    let (schedule, time_zone) = weekly_schedule(&config).expect("the weekly timer is enabled");

    // Assert — the configured zone shifts the instant away from UTC.
    assert_eq!(
        schedule.next_after(at, &time_zone),
        schedule.next_after(at, &new_york)
    );
    assert_ne!(
        schedule.next_after(at, &time_zone),
        schedule.next_after(at, &TimeZone::UTC)
    );
}

#[test]
fn test_weekly_schedule_system_zone_matches_the_system_occurrence() {
    // Arrange — the default `system` value and the sampled instant.
    let config = weekly_config("wed", "08:00");
    let at = instant(2024, 3, 7, 12, 0);
    let system = TimeZone::try_system().unwrap_or(TimeZone::UTC);

    // Act
    let (schedule, time_zone) = weekly_schedule(&config).expect("the weekly timer is enabled");

    // Assert — `system` keeps the pre-existing system-zone behaviour.
    assert_eq!(
        schedule.next_after(at, &time_zone),
        schedule.next_after(at, &system)
    );
}

#[test]
fn test_weekly_schedule_unknown_zone_falls_back_to_system() {
    // Arrange — a zone that the bundled database cannot resolve.
    let mut config = weekly_config("wed", "08:00");
    config.daemon.schedule_timezone = "No/Such_Zone".to_owned();
    let at = instant(2024, 3, 7, 12, 0);
    let system = TimeZone::try_system().unwrap_or(TimeZone::UTC);

    // Act
    let (schedule, time_zone) = weekly_schedule(&config).expect("the weekly timer is enabled");

    // Assert — the unresolvable zone keeps the system-zone fallback.
    assert_eq!(
        schedule.next_after(at, &time_zone),
        schedule.next_after(at, &system)
    );
}

#[test]
fn test_warn_unknown_time_zone_logs_once() {
    // Arrange — one capturing subscriber and one warning slot.
    let (capture, _guard) = capture_logs();
    let warned = AtomicBool::new(false);

    // Act — the fallback runs twice.
    warn_unknown_time_zone(&warned, "No/Such_Zone", "unknown time zone");
    warn_unknown_time_zone(&warned, "No/Such_Zone", "unknown time zone");

    // Assert — the operator sees one warning, not one per schedule read.
    let text = capture.text();
    assert_eq!(
        text.matches("cannot resolve the configured time zone")
            .count(),
        1,
        "the unknown-zone warning must be logged once: {text}"
    );
}

// SPDX-License-Identifier: MIT

//! Hold the runtime state shared by the daemon loop and the control plane.
//!
//! [`Shared`] owns the modem client, the probe set, the live configuration, the
//! reboot policy, the published [`Status`] and the cycle lock. One instance
//! lives behind a [`std::sync::Arc`] for the whole process, so the loop and a
//! control request read and write the same state.
//!
//! # Lock order
//!
//! A caller takes the locks in this order and releases each one before it takes
//! the next:
//!
//! 1. `cycle_lock`: one cycle at a time. The loop `try_lock`s it and skips the
//!    tick when a control request holds it.
//! 2. `config_lock`: one `POST /v1/reload` read-validate-replace at a time.
//! 3. `config`: a short read that clones the configuration, then releases it.
//! 4. `policy`: a short synchronous update, never held across an `.await`.
//! 5. `scheduled_next` and `scheduled_weekly_next`: short synchronous timer
//!    updates, never held across an `.await`.
//! 6. `api_failures` and `stuck_until`: a short counter or deadline update,
//!    never held across an `.await`.
//! 7. `client`: a `tokio::sync::Mutex` held across the modem call.
//! 8. `status`: the last write, after the modem call returns.
//!
//! No `std` lock is held across an `.await`, and `policy`, `scheduled_next`,
//! `scheduled_weekly_next`, `api_failures` or `stuck_until` is never nested
//! inside `status` or `config`.
//! [`Shared::status_snapshot`] reads `status`, releases it, then reads `policy`.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jiff::tz::TimeZone;
use sagemcom_api::{ApiError, WanStatus};
use sagemcom_config::Config;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::Instant;

use crate::client::ModemClient;
use crate::ladder::{self, LadderInput, LadderOutcome, WanOutcome, outcome_from_status};
use crate::policy::{self, Decision, Policy, PolicyConfig};
use crate::probes::{LinkStatus, Probes};
use crate::schedule::WeeklySchedule;

/// Report the last observed WAN state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WanState {
    /// Report a WAN status of up.
    Up,
    /// Report a WAN status of down.
    Down,
    /// Report an unknown WAN state, or one that no cycle observed yet.
    #[default]
    Unknown,
}

/// Report the state of one step in a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepState {
    /// Report a usable link or an up WAN.
    Up,
    /// Report a down link or a down WAN.
    Down,
    /// Report a step that succeeded.
    Ok,
    /// Report a step that failed.
    Failed,
    /// Report a step whose result is unavailable.
    Unknown,
    /// Report a step that did not run.
    Skipped,
}

/// Report why the daemon rebooted the modem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RebootReason {
    /// Report a reboot that the failure threshold triggered.
    Threshold,
    /// Report a reboot that an operator requested.
    Manual,
    /// Report a reboot that the periodic timer triggered.
    Scheduled,
}

/// Report why a cycle ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CycleOrigin {
    /// Report a cycle that the monitor loop started on its interval.
    Scheduled,
    /// Report a cycle that `POST /v1/check` started.
    Manual,
}

/// Hold one reboot and the reason it happened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebootRecord {
    /// Set the time of the reboot attempt.
    pub at: SystemTime,
    /// Set the reason for the reboot.
    pub reason: RebootReason,
}

/// Hold the four step states of one check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Steps {
    /// Report the local-link step.
    pub link: StepState,
    /// Report the modem TCP step.
    pub modem: StepState,
    /// Report the WAN status step.
    pub wan: StepState,
    /// Report the site step.
    pub sites: StepState,
}

/// Hold the result of one check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckReport {
    /// Set the time the check started.
    pub at: SystemTime,
    /// Report whether the check succeeded.
    pub ok: bool,
    /// Hold the state of the four steps.
    pub steps: Steps,
}

/// Hold the state that a control request reports.
///
/// This type is not the wire format: `status_body` renders the documented
/// `GET /v1/status` body, because it formats each timestamp at the edge.
#[derive(Debug, Clone)]
pub struct Status {
    /// Report the seconds since the daemon started.
    pub uptime_secs: u64,
    /// Hold the last completed check, or `None` before the first one.
    pub last_check: Option<CheckReport>,
    /// Report the consecutive failures that the last counted cycle left.
    pub consecutive_failures: u32,
    /// Hold the last reboot, or `None` when the daemon has not rebooted.
    pub last_reboot: Option<RebootRecord>,
    /// Report the reboots inside the rolling window.
    pub reboots_last_24h: usize,
    /// Report the seconds that the cooldown still suppresses a reboot.
    pub cooldown_remaining_secs: u64,
    /// Report the last observed WAN state.
    pub wan_state: WanState,
    /// Report the daemon crate version.
    pub version: &'static str,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            uptime_secs: 0,
            last_check: None,
            consecutive_failures: 0,
            last_reboot: None,
            reboots_last_24h: 0,
            cooldown_remaining_secs: 0,
            wan_state: WanState::Unknown,
            version: env!("CARGO_PKG_VERSION"),
        }
    }
}

/// Set the number of seconds in one day.
const SECONDS_PER_DAY: i64 = 86_400;
/// Set the last second that year 9999 can represent in RFC 3339.
const MAX_RFC3339_SECS: i64 = 253_402_300_799;
/// Set the fallback periodic-reboot interval, the 30-day schema ceiling.
const MAX_SCHEDULED_INTERVAL: Duration = Duration::from_secs(2_592_000);
/// Set the time-zone spelling that selects the system zone.
const SYSTEM_TIME_ZONE: &str = "system";

/// Format one instant as the UTC RFC 3339 timestamp of the status body.
///
/// The formatter uses Howard Hinnant's `civil_from_days` calendar arithmetic,
/// so the daemon needs no calendar crate (`DESIGN.md` §11.2). An instant before
/// 1970 clamps to `1970-01-01T00:00:00Z`, and an instant after year 9999 clamps
/// to `9999-12-31T23:59:59Z`. Sub-second parts are truncated.
#[must_use]
pub fn rfc3339(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
        .min(MAX_RFC3339_SECS);
    let days = seconds.div_euclid(SECONDS_PER_DAY);
    let second_of_day = seconds.rem_euclid(SECONDS_PER_DAY);
    let (year, month, day) = civil_from_days(days);
    let hour = second_of_day / 3_600;
    let minute = (second_of_day % 3_600) / 60;
    let second = second_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Return the civil date of one count of days since 1970-01-01.
///
/// This is Hinnant's `civil_from_days`: `div_euclid` keeps the era arithmetic
/// correct for every day of the proleptic Gregorian calendar.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

/// Build the `GET /v1/status` body of one published status.
///
/// Every timestamp is formatted at this edge (`DESIGN.md` §11.2). The body
/// holds no configuration and no credential.
#[must_use]
pub(crate) fn status_body(status: &Status) -> Value {
    json!({
        "uptime_secs": status.uptime_secs,
        "last_check": status.last_check.as_ref().map(check_body),
        "consecutive_failures": status.consecutive_failures,
        "last_reboot": status.last_reboot.as_ref().map(reboot_body),
        "reboots_last_24h": status.reboots_last_24h,
        "cooldown_remaining_secs": status.cooldown_remaining_secs,
        "wan_state": wan_literal(status.wan_state),
        "version": status.version,
    })
}

/// Build the body of one check report.
pub(crate) fn check_body(report: &CheckReport) -> Value {
    json!({
        "at": rfc3339(report.at),
        "ok": report.ok,
        "steps": {
            "link": step_literal(report.steps.link),
            "modem": step_literal(report.steps.modem),
            "wan": step_literal(report.steps.wan),
            "sites": step_literal(report.steps.sites),
        },
    })
}

/// Build the body of one reboot record.
fn reboot_body(record: &RebootRecord) -> Value {
    json!({
        "at": rfc3339(record.at),
        "reason": reboot_literal(record.reason),
    })
}

/// Return the documented literal of one step state.
const fn step_literal(state: StepState) -> &'static str {
    match state {
        StepState::Up => "up",
        StepState::Down => "down",
        StepState::Ok => "ok",
        StepState::Failed => "failed",
        StepState::Unknown => "unknown",
        StepState::Skipped => "skipped",
    }
}

/// Return the documented literal of one WAN state.
const fn wan_literal(state: WanState) -> &'static str {
    match state {
        WanState::Up => "up",
        WanState::Down => "down",
        WanState::Unknown => "unknown",
    }
}

/// Return the documented literal of one reboot reason.
const fn reboot_literal(reason: RebootReason) -> &'static str {
    match reason {
        RebootReason::Threshold => "threshold",
        RebootReason::Manual => "manual",
        RebootReason::Scheduled => "scheduled",
    }
}

/// Take one state mutex, aborting on a poisoned lock.
///
/// Recovering a poison would serve state from a thread that panicked halfway
/// through an update, so the daemon refuses to continue instead.
#[expect(clippy::expect_used, reason = "a poisoned lock is a bug")]
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("the state lock is not poisoned")
}

/// Take one state read lock, aborting on a poisoned lock.
#[expect(clippy::expect_used, reason = "a poisoned lock is a bug")]
fn read<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().expect("the state lock is not poisoned")
}

/// Take one state write lock, aborting on a poisoned lock.
#[expect(clippy::expect_used, reason = "a poisoned lock is a bug")]
fn write<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().expect("the state lock is not poisoned")
}

/// Hold the runtime that the loop and the control plane share.
///
/// The daemon builds one instance from the logged-in client and owns it for the
/// whole run. The loop and a control request both take `cycle_lock` before they
/// run a cycle, so a manual check and a scheduled check cannot overlap.
pub struct Shared {
    /// Hold the modem client behind an async lock.
    client: AsyncMutex<Box<dyn ModemClient + Send>>,
    /// Hold the host probes; the control plane shares them across tasks.
    probes: Box<dyn Probes + Send + Sync>,
    /// Hold the live configuration that a control request may replace.
    config: RwLock<Config>,
    /// Hold the failures and reboots that the cycle observed.
    policy: Mutex<Policy>,
    /// Hold the next instant at which the periodic timer may reboot.
    scheduled_next: Mutex<Option<Instant>>,
    /// Hold the next instant at which the weekly timer may reboot.
    scheduled_weekly_next: Mutex<Option<SystemTime>>,
    /// Count the consecutive API transport failures after a good TCP probe.
    api_failures: Mutex<u32>,
    /// Hold the instant until which the modem is quarantined as stuck.
    stuck_until: Mutex<Option<Instant>>,
    /// Hold the state that the last check published.
    status: RwLock<Status>,
    /// Serialise the scheduled cycle and a control check.
    cycle_lock: AsyncMutex<()>,
    /// Serialise a configuration read-merge-persist-replace.
    config_lock: AsyncMutex<()>,
    /// Trigger the daemon shutdown.
    shutdown: watch::Sender<bool>,
    /// Hold the configuration path that the daemon loaded.
    config_path: PathBuf,
    /// Hold the clock start that uptime and the policy share.
    started: Instant,
    /// Hold the owner uid that the control plane checks after bind.
    owner_uid: AtomicU32,
}

impl Shared {
    /// Build one shared runtime from the long-lived inputs.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "the one constructor takes every long-lived input"
    )]
    pub fn new(
        client: Box<dyn ModemClient + Send>,
        probes: Box<dyn Probes + Send + Sync>,
        config: Config,
        config_path: PathBuf,
        shutdown: watch::Sender<bool>,
    ) -> Self {
        Self {
            client: AsyncMutex::new(client),
            probes,
            config: RwLock::new(config),
            policy: Mutex::new(Policy::new()),
            scheduled_next: Mutex::new(None),
            scheduled_weekly_next: Mutex::new(None),
            api_failures: Mutex::new(0),
            stuck_until: Mutex::new(None),
            status: RwLock::new(Status::default()),
            cycle_lock: AsyncMutex::new(()),
            config_lock: AsyncMutex::new(()),
            shutdown,
            config_path,
            started: Instant::now(),
            owner_uid: AtomicU32::new(0),
        }
    }

    /// Return a clone of the live configuration.
    #[must_use]
    pub fn config(&self) -> Config {
        read(&self.config).clone()
    }

    /// Replace the live configuration after a successful persist.
    ///
    /// A changed periodic interval or weekly schedule clears the armed
    /// deadline, so the next scheduled cycle re-arms one interval or one
    /// occurrence from then instead of waiting for a deadline that the old
    /// value fixed. A stuck cooldown that the new configuration disables ends
    /// at once, so the operator's off switch works without a restart.
    pub(crate) fn replace_config(&self, config: Config) {
        let (interval_changed, weekly_changed) = {
            let current = read(&self.config);
            (
                current.daemon.scheduled_reboot_secs != config.daemon.scheduled_reboot_secs,
                current.daemon.scheduled_reboot_weekday != config.daemon.scheduled_reboot_weekday
                    || current.daemon.scheduled_reboot_time != config.daemon.scheduled_reboot_time,
            )
        };
        let stuck_disabled = config.daemon.stuck_modem_cooldown_secs == 0;
        *write(&self.config) = config;
        if interval_changed {
            *self.scheduled_next() = None;
        }
        if weekly_changed {
            *self.scheduled_weekly_next() = None;
        }
        if stuck_disabled {
            *self.stuck_slot() = None;
        }
    }

    /// Return the status with the current uptime and policy values.
    #[must_use]
    pub fn status_snapshot(&self) -> Status {
        let mut status = read(&self.status).clone();
        status.uptime_secs = self.uptime_secs();
        let now = Instant::now();
        let policy = self.policy();
        status.consecutive_failures = policy.consecutive_failures();
        status.reboots_last_24h = policy.reboot_count(now);
        status.cooldown_remaining_secs = policy.cooldown_remaining(now).as_secs();
        status
    }

    /// Return a clone of the shutdown trigger.
    #[must_use]
    pub fn shutdown(&self) -> watch::Sender<bool> {
        self.shutdown.clone()
    }

    /// Send the shutdown request, logging a channel whose receiver is gone.
    pub(crate) fn request_shutdown(&self) {
        if let Err(error) = self.shutdown.send(true) {
            tracing::warn!(%error, "the shutdown receiver is gone");
        }
    }

    /// Return the lock that serialises one cycle.
    #[must_use]
    pub fn cycle_lock(&self) -> &AsyncMutex<()> {
        &self.cycle_lock
    }

    /// Return the lock that serialises one configuration replacement.
    pub(crate) fn config_lock(&self) -> &AsyncMutex<()> {
        &self.config_lock
    }

    /// Return the modem client lock.
    #[must_use]
    pub(crate) fn client(&self) -> &AsyncMutex<Box<dyn ModemClient + Send>> {
        &self.client
    }

    /// Return the policy lock, with poison refused.
    pub(crate) fn policy(&self) -> MutexGuard<'_, Policy> {
        lock(&self.policy)
    }

    /// Return the periodic-timer lock, with poison refused.
    pub(crate) fn scheduled_next(&self) -> MutexGuard<'_, Option<Instant>> {
        lock(&self.scheduled_next)
    }

    /// Return the weekly-timer lock, with poison refused.
    pub(crate) fn scheduled_weekly_next(&self) -> MutexGuard<'_, Option<SystemTime>> {
        lock(&self.scheduled_weekly_next)
    }

    /// Return the stuck-deadline slot, with poison refused.
    fn stuck_slot(&self) -> MutexGuard<'_, Option<Instant>> {
        lock(&self.stuck_until)
    }

    /// Return the instant until which the modem is quarantined, if any.
    #[must_use]
    pub(crate) fn stuck_until(&self) -> Option<Instant> {
        *self.stuck_slot()
    }

    /// Return whether the stuck quarantine is still running.
    #[must_use]
    pub(crate) fn is_stuck(&self) -> bool {
        self.stuck_until()
            .is_some_and(|until| until > Instant::now())
    }

    /// Count one API transport failure and return the new total.
    pub(crate) fn record_api_failure(&self) -> u32 {
        let mut failures = lock(&self.api_failures);
        *failures = failures.saturating_add(1);
        *failures
    }

    /// Clear the API failure count after a success.
    pub(crate) fn reset_api_failures(&self) {
        *lock(&self.api_failures) = 0;
    }

    /// Return the current consecutive API failure count.
    ///
    /// The count feeds the stuck quarantine and resets after a successful WAN
    /// read, so an operator can read it next to the published status.
    #[must_use]
    pub fn api_failures(&self) -> u32 {
        *lock(&self.api_failures)
    }

    /// Quarantine the modem for one cooldown after a transport failure.
    ///
    /// The stuck declaration defers both reboot timers, so neither fires on
    /// resumption, and it logs one warning with the evidence an operator
    /// needs. `failures` is the same dedicated API failure count that the
    /// caller compared with the threshold. No reboot is attempted, because the
    /// reboot RPC uses the same hung endpoint.
    pub(crate) fn mark_stuck(&self, cooldown: Duration, failures: u32) {
        let now = Instant::now();
        let until = now.checked_add(cooldown).unwrap_or(now);
        *self.stuck_slot() = Some(until);
        self.advance_scheduled_slot(now);
        self.arm_weekly_slot(SystemTime::now());
        let threshold = self.config().daemon.failure_threshold;
        let resume_after = resume_epoch_secs(cooldown);
        tracing::warn!(
            failures,
            threshold,
            stuck_secs = cooldown.as_secs(),
            resume_after,
            "the modem API is stuck; it needs a power cycle; \
             no connection attempt for the configured cooldown"
        );
    }

    /// End the stuck quarantine and move both timers forward.
    ///
    /// The periodic timer restarts one interval from now and the weekly slot
    /// re-arms at its next occurrence, so resumption runs exactly one attempt
    /// and neither timer fires at once.
    pub(crate) fn resume_after_stuck(&self) {
        *self.stuck_slot() = None;
        self.advance_scheduled_slot(Instant::now());
        self.arm_weekly_slot(SystemTime::now());
        tracing::info!("the stuck cooldown ended; resuming the checks");
    }

    /// Return the configuration path that the daemon loaded.
    #[must_use]
    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    /// Return the uid that the control plane accepts, or `0` before bind.
    #[must_use]
    pub fn owner_uid(&self) -> u32 {
        self.owner_uid.load(Ordering::SeqCst)
    }

    /// Set the uid that the control plane accepts after it binds.
    pub fn set_owner_uid(&self, uid: u32) {
        self.owner_uid.store(uid, Ordering::SeqCst);
    }

    /// Run one cycle and publish its report and policy state.
    ///
    /// The caller must hold [`Shared::cycle_lock`]. A cycle that runs inside a
    /// stuck cooldown performs no probe and no modem call. The steps follow
    /// `DESIGN.md` §10.2: link, modem, WAN status, sites, then one ladder
    /// decision. The cycle reads one configuration snapshot at the top, counts
    /// at most one failure, and never counts a probe that cannot run. An auth
    /// or session error on the WAN call returns `relogin` with no report and no
    /// count, because the loop owns the re-login. A [`CycleOrigin::Manual`]
    /// cycle records a failure but never actuates the reboot; the next scheduled
    /// cycle decides. After a scheduled cycle publishes, it also runs the
    /// periodic timer unless the steps already rebooted or the cycle needs a
    /// re-login, because a reboot against an invalid session would fail
    /// (`DESIGN.md` §10.3).
    #[must_use]
    pub(crate) async fn run_cycle(&self, origin: CycleOrigin) -> CycleRun {
        if self.is_stuck() {
            tracing::debug!("the modem API is stuck; the cycle is skipped without a modem call");
            let run = CycleRun {
                report: None,
                relogin: false,
                aborted: true,
            };
            self.log_cycle_summary(&run, origin);
            return run;
        }
        let config = self.config();
        let at = SystemTime::now();
        let now = Instant::now();
        let reboots_before = self.policy().reboot_count(now);
        let run = match self.run_steps(&config, at, now, origin).await {
            CycleDone::Report {
                report,
                wan_state,
                aborted,
            } => self.publish(report, wan_state, aborted),
            CycleDone::Relogin => CycleRun {
                report: None,
                relogin: true,
                aborted: true,
            },
        };
        if origin == CycleOrigin::Scheduled && !run.relogin {
            let rebooted = self.policy().reboot_count(now) != reboots_before;
            let policy_values = policy_config(&config);
            if rebooted {
                self.advance_scheduled_slot(now);
                self.arm_weekly_slot(at);
            } else {
                self.maybe_scheduled_reboot(now, &policy_values).await;
                self.maybe_weekly_reboot(at, &policy_values).await;
            }
        }
        if run.relogin {
            tracing::info!("a re-login was requested");
        }
        self.log_cycle_summary(&run, origin);
        run
    }

    /// Log the one summary that every completed cycle emits.
    ///
    /// The summary is the operator's main signal: one `info!` line per cycle,
    /// from the loop and from `POST /v1/check`, including the skip, abort and
    /// re-login paths.
    fn log_cycle_summary(&self, run: &CycleRun, origin: CycleOrigin) {
        let steps = run.report.as_ref().map(|report| &report.steps);
        let link = steps.map_or("skipped", |steps| step_literal(steps.link));
        let modem = steps.map_or("skipped", |steps| step_literal(steps.modem));
        let wan = steps.map_or("skipped", |steps| step_literal(steps.wan));
        let sites = steps.map_or("skipped", |steps| step_literal(steps.sites));
        let now = Instant::now();
        let (failures, reboots, cooldown) = {
            let policy = self.policy();
            (
                policy.consecutive_failures(),
                policy.reboot_count(now),
                policy.cooldown_remaining(now).as_secs(),
            )
        };
        tracing::info!(
            ok = run.report.as_ref().is_some_and(|report| report.ok),
            link = %link,
            modem = %modem,
            wan = %wan,
            sites = %sites,
            outcome = %cycle_outcome(run),
            failures,
            reboots_last_24h = reboots,
            cooldown_secs = cooldown,
            origin = %origin_literal(origin),
            "the cycle finished"
        );
    }

    /// Fire the periodic reboot when its timer is due.
    ///
    /// The first scheduled cycle arms the timer one full interval ahead, so a
    /// reboot never fires at startup. The slot moves forward before any I/O, so
    /// one due timer fires at most once. A positive interval that the rolling
    /// cap refuses is logged by the policy layer and never retried
    /// (`DESIGN.md` §10.3).
    pub(crate) async fn maybe_scheduled_reboot(&self, now: Instant, config: &PolicyConfig) {
        let secs = self.config().daemon.scheduled_reboot_secs;
        if secs <= 0 {
            *self.scheduled_next() = None;
            return;
        }
        let stored = *self.scheduled_next();
        let Some(due) = stored else {
            *self.scheduled_next() = Some(scheduled_deadline(now, secs));
            return;
        };
        if now < due {
            return;
        }
        *self.scheduled_next() = Some(scheduled_deadline(now, secs));
        let accepted = {
            let mut policy = self.policy();
            policy.request_scheduled(now, config)
        };
        if !accepted {
            return;
        }
        self.fire_scheduled_reboot(now, secs).await;
    }

    /// Run one due scheduled reboot and log both ends of it.
    async fn fire_scheduled_reboot(&self, now: Instant, secs: i64) {
        let reboots = self.policy().reboot_count(now);
        tracing::info!(
            reason = %"scheduled",
            reboots = reboots,
            interval_secs = secs,
            "rebooting the modem"
        );
        let at = SystemTime::now();
        let result = {
            let mut client = self.client.lock().await;
            client.reboot().await
        };
        match &result {
            Ok(()) => {
                tracing::info!(
                    reason = %"scheduled",
                    outcome = %"ok",
                    "the reboot request finished"
                );
            }
            Err(error) => {
                tracing::error!(%error, "the scheduled reboot request failed; it is not retried");
                tracing::info!(
                    reason = %"scheduled",
                    outcome = %"failed",
                    "the reboot request finished"
                );
            }
        }
        self.record_last_reboot(at, RebootReason::Scheduled);
    }

    /// Fire the weekly reboot when its slot is due.
    ///
    /// The first scheduled cycle arms the slot at the next occurrence, so a
    /// reboot never fires at startup. The slot moves forward before any I/O, so
    /// one due slot fires at most once. A next occurrence that is not strictly
    /// after `now` (an instant the calendar cannot advance) clears the slot
    /// instead of storing a deadline that is already due, so a broken schedule
    /// cannot fire every cycle. A reboot that the rolling cap refuses is logged
    /// by the policy layer and never retried.
    pub(crate) async fn maybe_weekly_reboot(&self, now: SystemTime, config: &PolicyConfig) {
        let daemon = self.config();
        let Some((schedule, tz)) = weekly_schedule(&daemon) else {
            *self.scheduled_weekly_next() = None;
            return;
        };
        let stored = *self.scheduled_weekly_next();
        let Some(due) = stored else {
            *self.scheduled_weekly_next() = weekly_occurrence(&schedule, &tz, now);
            return;
        };
        if now < due {
            return;
        }
        let Some(next) = weekly_occurrence(&schedule, &tz, now) else {
            *self.scheduled_weekly_next() = None;
            return;
        };
        *self.scheduled_weekly_next() = Some(next);
        let accepted = {
            let mut policy = self.policy();
            policy.request_scheduled(Instant::now(), config)
        };
        if !accepted {
            return;
        }
        self.fire_weekly_reboot().await;
    }

    /// Run one weekly reboot and log both ends of it.
    async fn fire_weekly_reboot(&self) {
        let reboots = self.policy().reboot_count(Instant::now());
        tracing::info!(
            reason = %"weekly",
            reboots = reboots,
            "rebooting the modem"
        );
        let result = {
            let mut client = self.client.lock().await;
            client.reboot().await
        };
        match &result {
            Ok(()) => {
                tracing::info!(
                    reason = %"weekly",
                    outcome = %"ok",
                    "the reboot request finished"
                );
            }
            Err(error) => {
                tracing::error!(%error, "the weekly reboot request failed; it is not retried");
                tracing::info!(
                    reason = %"weekly",
                    outcome = %"failed",
                    "the reboot request finished"
                );
            }
        }
        self.record_last_reboot(SystemTime::now(), RebootReason::Scheduled);
    }

    /// Move the weekly slot to its next occurrence without firing it.
    ///
    /// A cycle that already rebooted must not fire the weekly timer too, so it
    /// defers the slot. A disabled weekly schedule clears it, and a next
    /// occurrence that the calendar cannot advance past `now` clears it too.
    fn arm_weekly_slot(&self, now: SystemTime) {
        let config = self.config();
        let Some((schedule, tz)) = weekly_schedule(&config) else {
            *self.scheduled_weekly_next() = None;
            return;
        };
        *self.scheduled_weekly_next() = weekly_occurrence(&schedule, &tz, now);
    }

    /// Move both timers forward after a manual reboot.
    ///
    /// A successful manual reboot must not be followed minutes later by a
    /// scheduled or weekly one, so it defers both slots. A disabled timer
    /// clears its slot.
    pub(crate) fn defer_scheduled_reboot(&self, now: Instant) {
        self.advance_scheduled_slot(now);
        self.arm_weekly_slot(SystemTime::now());
    }

    /// Move the periodic timer forward without firing it.
    fn advance_scheduled_slot(&self, now: Instant) {
        let secs = self.config().daemon.scheduled_reboot_secs;
        if secs <= 0 {
            *self.scheduled_next() = None;
            return;
        }
        *self.scheduled_next() = Some(scheduled_deadline(now, secs));
    }

    /// Run the steps of one cycle and report how it ended.
    #[expect(
        clippy::too_many_arguments,
        reason = "the snapshot, the two clock reads and the origin are the whole cycle input"
    )]
    async fn run_steps(
        &self,
        config: &Config,
        at: SystemTime,
        now: Instant,
        origin: CycleOrigin,
    ) -> CycleDone {
        let Some(link) = self.link_state(config) else {
            return CycleDone::report(skipped_report(at), None);
        };
        if link == LinkStatus::Down {
            tracing::debug!("the local link is down; the cycle is skipped");
            return CycleDone::report(skipped_report(at), None);
        }
        let policy_values = policy_config(config);
        if !self.modem_reachable(config).await {
            tracing::warn!("the modem does not answer; the cycle counts one failure");
            self.count_failure(now, &policy_values, origin).await;
            return CycleDone::abort(modem_report(at), None);
        }
        let wan = match self.wan_step().await {
            Ok(wan) => {
                // A good WAN read proves the API answers, so the consecutive
                // count restarts even when a later step fails.
                self.reset_api_failures();
                wan
            }
            Err(StepError::Relogin) => return CycleDone::Relogin,
            Err(StepError::Transport { api_unresponsive }) => {
                tracing::warn!("the WAN status call failed; the cycle counts one failure");
                self.count_api_failure(now, &policy_values, origin, api_unresponsive)
                    .await;
                return CycleDone::abort(wan_report(at), Some(WanState::Unknown));
            }
        };
        let Some(sites) = self.sites_step(config).await else {
            return CycleDone::report(probe_report(at, wan), Some(WanState::from(wan)));
        };
        let outcome = ladder::decide(LadderInput {
            link,
            modem: true,
            wan,
            sites,
        });
        match outcome {
            LadderOutcome::Failure => self.count_failure(now, &policy_values, origin).await,
            LadderOutcome::Success => self.record_success(),
            LadderOutcome::Skip => {}
        }
        CycleDone::report(
            complete_report(at, wan, sites, outcome),
            Some(WanState::from(wan)),
        )
    }

    /// Read the link, or report that the probe cannot run.
    fn link_state(&self, config: &Config) -> Option<LinkStatus> {
        match self.probes.link(&config.daemon.interface) {
            Ok(link) => Some(link),
            Err(error) => {
                tracing::warn!(%error, "the link probe cannot run; the cycle counts nothing");
                None
            }
        }
    }

    /// Return whether the modem answers on its configured port.
    async fn modem_reachable(&self, config: &Config) -> bool {
        self.probes
            .modem(
                &config.modem.host,
                modem_port(config),
                probe_timeout(config),
            )
            .await
    }

    /// Read the WAN status, or report why the cycle must stop.
    async fn wan_step(&self) -> Result<WanOutcome, StepError> {
        let result = {
            let mut client = self.client.lock().await;
            client.wan_status().await
        };
        wan_outcome(result)
    }

    /// Run the site step, or report that the probe cannot run.
    async fn sites_step(&self, config: &Config) -> Option<bool> {
        match self
            .probes
            .sites(&config.probes.sites, probe_timeout(config))
            .await
        {
            Ok(sites) => Some(sites),
            Err(error) => {
                tracing::warn!(%error, "a probe cannot run; the cycle counts nothing");
                None
            }
        }
    }

    /// Record one failure, then let the policy decide whether to reboot.
    ///
    /// A manual cycle records the failure and can reach the threshold, but it
    /// never actuates: only the scheduled loop calls the modem, so a stray
    /// `POST /v1/check` cannot reboot without `confirm`.
    #[expect(
        clippy::too_many_arguments,
        reason = "the clock read, the policy values and the origin are the whole input"
    )]
    pub(crate) async fn count_failure(
        &self,
        now: Instant,
        config: &PolicyConfig,
        origin: CycleOrigin,
    ) {
        let decision = self.record_failure(now, config, origin);
        self.maybe_reboot(decision, now, config).await;
    }

    /// Record one WAN failure and quarantine a stuck modem.
    ///
    /// This arm runs only after the modem answered its TCP probe, so a
    /// transport-class failure here (`api_unresponsive`) means the API stopped
    /// responding while the port still answers: the stuck state. A failure the
    /// modem actually answered, such as a protocol error, records the policy
    /// failure and follows the existing reboot ladder without touching the
    /// stuck counter. A manual cycle records the policy failure but counts no
    /// API failure and never quarantines. A configured cooldown of zero keeps
    /// the pre-existing failure and reboot ladder. At the threshold the modem
    /// is marked stuck instead of rebooted, because the reboot RPC uses the
    /// same hung endpoint.
    #[expect(
        clippy::too_many_arguments,
        reason = "the clock read, the policy values, the origin and the transport class are the whole input"
    )]
    pub(crate) async fn count_api_failure(
        &self,
        now: Instant,
        config: &PolicyConfig,
        origin: CycleOrigin,
        api_unresponsive: bool,
    ) {
        let decision = self.record_failure(now, config, origin);
        if origin == CycleOrigin::Manual {
            return;
        }
        if !api_unresponsive {
            self.maybe_reboot(decision, now, config).await;
            return;
        }
        let failures = self.record_api_failure();
        let cooldown = stuck_cooldown(&self.config());
        if !cooldown.is_zero() && failures >= config.failure_threshold {
            self.mark_stuck(cooldown, failures);
            return;
        }
        self.maybe_reboot(decision, now, config).await;
    }

    /// Record one policy failure and return the reboot decision.
    ///
    /// A manual origin records the failure but returns
    /// [`Decision::None`], because the scheduled cycle decides.
    #[expect(
        clippy::too_many_arguments,
        reason = "the clock read, the policy values and the origin are the whole input"
    )]
    fn record_failure(&self, now: Instant, config: &PolicyConfig, origin: CycleOrigin) -> Decision {
        let decision = {
            let mut policy = self.policy();
            policy.record_failure(now);
            tracing::warn!(
                failures = policy.consecutive_failures(),
                threshold = config.failure_threshold,
                "the cycle recorded one failure"
            );
            policy::decide(now, &policy, config)
        };
        if origin == CycleOrigin::Manual {
            tracing::debug!("a manual check recorded a failure; the scheduled cycle decides");
            return Decision::None;
        }
        decision
    }

    /// Record one success and clear the API failure count.
    fn record_success(&self) {
        {
            let mut policy = self.policy();
            policy.record_success();
        }
        self.reset_api_failures();
    }

    /// Run the reboot that the pure policy allowed.
    ///
    /// The actuator records the attempt before the call and never retries a
    /// failed call. Recording before the call means a post-send I/O error still
    /// starts the cooldown, so the next failing cycle cannot send a second
    /// reboot (`DESIGN.md` §10.2-§10.3, §15.4).
    #[expect(
        clippy::too_many_arguments,
        reason = "the decision, the clock read and the policy values are the whole input"
    )]
    pub(crate) async fn maybe_reboot(
        &self,
        decision: Decision,
        now: Instant,
        config: &PolicyConfig,
    ) {
        match decision {
            Decision::None => {}
            Decision::SkipCooldown => {
                tracing::info!(
                    cooldown_secs = config.cooldown.as_secs(),
                    "a reboot is suppressed by the cooldown"
                );
            }
            Decision::SkipCap => {
                tracing::warn!(
                    max_reboots = config.max_reboots,
                    "a reboot is suppressed by the rolling cap"
                );
            }
            Decision::Reboot => {
                tracing::warn!(
                    failures = self.policy().consecutive_failures(),
                    cooldown_secs = config.cooldown.as_secs(),
                    "rebooting the modem after repeated failures"
                );
                {
                    let mut policy = self.policy();
                    policy.record_reboot(now, config);
                }
                self.fire_threshold_reboot(now).await;
            }
        }
    }

    /// Run one threshold reboot and log both ends of it.
    async fn fire_threshold_reboot(&self, now: Instant) {
        let reboots = self.policy().reboot_count(now);
        tracing::info!(
            reason = %"threshold",
            reboots = reboots,
            "rebooting the modem"
        );
        let at = SystemTime::now();
        let result = {
            let mut client = self.client.lock().await;
            client.reboot().await
        };
        match &result {
            Ok(()) => {
                tracing::info!(
                    reason = %"threshold",
                    outcome = %"ok",
                    "the reboot request finished"
                );
            }
            Err(error) => {
                tracing::error!(%error, "the reboot request failed; it is not retried");
                tracing::info!(
                    reason = %"threshold",
                    outcome = %"failed",
                    "the reboot request finished"
                );
            }
        }
        self.record_last_reboot(at, RebootReason::Threshold);
    }

    /// Store one report and the policy values that follow it.
    #[expect(
        clippy::too_many_arguments,
        reason = "the report, the WAN state and the abort flag are the whole input"
    )]
    fn publish(&self, report: CheckReport, wan_state: Option<WanState>, aborted: bool) -> CycleRun {
        self.store_status(&report, wan_state);
        CycleRun {
            report: Some(report),
            relogin: false,
            aborted,
        }
    }

    /// Write one report and the live policy values into the status.
    fn store_status(&self, report: &CheckReport, wan_state: Option<WanState>) {
        let now = Instant::now();
        let (failures, reboots, cooldown) = {
            let policy = self.policy();
            (
                policy.consecutive_failures(),
                policy.reboot_count(now),
                policy.cooldown_remaining(now).as_secs(),
            )
        };
        let mut status = write(&self.status);
        status.uptime_secs = self.uptime_secs();
        status.last_check = Some(report.clone());
        status.consecutive_failures = failures;
        status.reboots_last_24h = reboots;
        status.cooldown_remaining_secs = cooldown;
        if let Some(wan_state) = wan_state {
            status.wan_state = wan_state;
        }
    }

    /// Store the last reboot attempt.
    pub(crate) fn record_last_reboot(&self, at: SystemTime, reason: RebootReason) {
        let mut status = write(&self.status);
        status.last_reboot = Some(RebootRecord { at, reason });
    }

    /// Return the whole seconds since the daemon started.
    fn uptime_secs(&self) -> u64 {
        self.started.elapsed().as_secs()
    }
}

impl fmt::Debug for Shared {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Shared")
            .field("config_path", &self.config_path)
            .field("started", &self.started)
            .field("owner_uid", &self.owner_uid())
            .finish_non_exhaustive()
    }
}

/// Return the summary outcome of one cycle.
///
/// A cycle with a report is a success when the ladder allowed it and a failure
/// when the run aborted or a step failed. Every other report is a skip, because
/// the cycle proved nothing: the link was down or a probe could not run. A
/// re-login publishes no report, so it is a skip too.
fn cycle_outcome(run: &CycleRun) -> &'static str {
    let Some(report) = &run.report else {
        return "skip";
    };
    if report.ok {
        return "success";
    }
    let steps = &report.steps;
    if run.aborted || [steps.link, steps.modem, steps.wan, steps.sites].contains(&StepState::Failed)
    {
        "failure"
    } else {
        "skip"
    }
}

/// Return the summary literal of one cycle origin.
const fn origin_literal(origin: CycleOrigin) -> &'static str {
    match origin {
        CycleOrigin::Scheduled => "scheduled",
        CycleOrigin::Manual => "manual",
    }
}

/// Report the result of one cycle to its caller.
#[derive(Debug)]
pub(crate) struct CycleRun {
    /// Hold the report of a completed cycle, or `None` for a re-login.
    pub(crate) report: Option<CheckReport>,
    /// Report whether the loop must re-login before the next cycle.
    pub(crate) relogin: bool,
    /// Report whether the cycle stopped on a modem or WAN transport failure.
    pub(crate) aborted: bool,
}

/// Report why the WAN step stopped early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepError {
    /// Report a call that needs one re-login and counts nothing.
    Relogin,
    /// Report a failure that counts one policy failure.
    Transport {
        /// Report whether the API stopped answering behind a live TCP probe.
        api_unresponsive: bool,
    },
}

/// Report how one cycle ended before the caller publishes it.
#[derive(Debug)]
enum CycleDone {
    /// Report a completed cycle and the WAN state it observed.
    Report {
        /// Hold the report to publish.
        report: CheckReport,
        /// Hold the WAN state, or `None` when the WAN step did not run.
        wan_state: Option<WanState>,
        /// Report whether a modem or WAN transport failure stopped the cycle.
        aborted: bool,
    },
    /// Report that the WAN call needs one re-login.
    Relogin,
}

impl CycleDone {
    /// Build a cycle that ran to its end, or stopped at a probe that could not
    /// run.
    fn report(report: CheckReport, wan_state: Option<WanState>) -> Self {
        Self::Report {
            report,
            wan_state,
            aborted: false,
        }
    }

    /// Build a cycle that a modem or WAN transport failure stopped.
    fn abort(report: CheckReport, wan_state: Option<WanState>) -> Self {
        Self::Report {
            report,
            wan_state,
            aborted: true,
        }
    }
}

/// Map one WAN status result to the ladder outcome.
///
/// A REST-only firmware reports `NotSupportedInRest`, and a firmware without
/// the WAN path reports `UnknownPath`; both mean the status is unavailable, so
/// they are [`WanOutcome::Unknown`] rather than a transport fault. An auth or
/// session error propagates for one re-login. Every other API error is a
/// transport-class failure for the ladder, but [`api_unresponsive`] decides
/// whether the modem's API stopped answering; only that class feeds the stuck
/// counter (`DESIGN.md` §10.2 rule 4).
fn wan_outcome(result: Result<WanStatus, ApiError>) -> Result<WanOutcome, StepError> {
    match result {
        Ok(status) => Ok(outcome_from_status(&status.status)),
        Err(ApiError::NotSupportedInRest(_) | ApiError::UnknownPath(_)) => Ok(WanOutcome::Unknown),
        Err(error) if error.is_relogin_trigger() => Err(StepError::Relogin),
        Err(error) => Err(StepError::Transport {
            api_unresponsive: api_unresponsive(&error),
        }),
    }
}

/// Return whether one WAN error means the modem's API stopped answering.
///
/// Only a connection, request, login or TLS failure counts. A protocol, router
/// or unknown error is a reply the modem sent, so the API is still responsive
/// and the stuck counter must not move.
fn api_unresponsive(error: &ApiError) -> bool {
    matches!(
        error,
        ApiError::Connection(_) | ApiError::Timeout | ApiError::LoginTimeout | ApiError::Tls(_)
    )
}

/// Build the pure policy configuration from the validated daemon settings.
///
/// An out-of-range value must never make the policy more eager than the
/// configuration: a threshold or cap that does not fit `u32` becomes `u32::MAX`
/// rather than a small number. `probe_timeout` keeps its positive clamp,
/// because zero would disable the guard it configures.
pub(crate) fn policy_config(config: &Config) -> PolicyConfig {
    PolicyConfig {
        failure_threshold: u32::try_from(config.daemon.failure_threshold).unwrap_or(u32::MAX),
        cooldown: Duration::from_secs(
            u64::try_from(config.daemon.reboot_cooldown_secs).unwrap_or(0),
        ),
        max_reboots: u32::try_from(config.daemon.max_reboots_per_run).unwrap_or(u32::MAX),
    }
}

/// Return the configured stuck-modem cooldown; `0` disables the quarantine.
///
/// A negative value in a directly built daemon also disables it, because no
/// cooldown is more permissive than the configuration.
pub(crate) fn stuck_cooldown(config: &Config) -> Duration {
    Duration::from_secs(u64::try_from(config.daemon.stuck_modem_cooldown_secs).unwrap_or(0))
}

/// Return the epoch second at which one stuck cooldown ends.
///
/// The value feeds the stuck warning. An instant that `SystemTime::checked_add`
/// cannot represent, or one before the epoch, reports `0`.
fn resume_epoch_secs(cooldown: Duration) -> u64 {
    SystemTime::now()
        .checked_add(cooldown)
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Return the parsed weekly schedule and its configured time zone, or `None`.
///
/// A configuration that omits either key disables the weekly timer. A pair that
/// the schema would reject also disables it, so a directly built daemon cannot
/// panic here.
fn weekly_schedule(config: &Config) -> Option<(WeeklySchedule, TimeZone)> {
    let weekday = config.daemon.scheduled_reboot_weekday.trim();
    let time = config.daemon.scheduled_reboot_time.trim();
    if weekday.is_empty() || time.is_empty() {
        return None;
    }
    let schedule = WeeklySchedule::parse(weekday, time).ok()?;
    Some((
        schedule,
        configured_time_zone(&config.daemon.schedule_timezone),
    ))
}

/// Return the time zone that the weekly schedule resolves in.
///
/// `system` selects the system zone. Any other value resolves through the
/// bundled `jiff` database. Validation already rejects an unknown zone at load
/// and at `config set`, so an unresolvable value here is defence in depth: it
/// falls back to the system zone and logs one warning.
fn configured_time_zone(name: &str) -> TimeZone {
    if name == SYSTEM_TIME_ZONE {
        return system_time_zone();
    }
    match TimeZone::get(name) {
        Ok(time_zone) => time_zone,
        Err(error) => {
            warn_unknown_time_zone(&UNKNOWN_TIME_ZONE_WARNED, name, &error.to_string());
            system_time_zone()
        }
    }
}

/// Return the next occurrence that is strictly after `now`, or `None`.
///
/// [`WeeklySchedule::next_after`] returns `after` unchanged when the instant or
/// date cannot advance. That is not a usable deadline, so the caller clears the
/// slot rather than storing a time that is already due.
fn weekly_occurrence(
    schedule: &WeeklySchedule,
    tz: &TimeZone,
    now: SystemTime,
) -> Option<SystemTime> {
    let next = schedule.next_after(now, tz);
    (next > now).then_some(next)
}

/// Report whether the daemon has already logged its UTC fallback warning.
static UTC_FALLBACK_WARNED: AtomicBool = AtomicBool::new(false);
/// Report whether the daemon has already logged its unknown-zone warning.
static UNKNOWN_TIME_ZONE_WARNED: AtomicBool = AtomicBool::new(false);

/// Return the system time zone, or UTC when the system supplies none.
///
/// The fallback is logged once: a host without a readable time zone would
/// otherwise warn on every cycle that reads the weekly schedule.
fn system_time_zone() -> TimeZone {
    match TimeZone::try_system() {
        Ok(time_zone) => time_zone,
        Err(error) => {
            warn_utc_fallback(&UTC_FALLBACK_WARNED, &error.to_string());
            TimeZone::UTC
        }
    }
}

/// Warn once that the daemon falls back to UTC.
fn warn_utc_fallback(warned: &AtomicBool, detail: &str) {
    if warned.swap(true, Ordering::Relaxed) {
        return;
    }
    tracing::warn!(
        %detail,
        "cannot read the system time zone; falling back to UTC"
    );
}

/// Warn once that the daemon falls back to the system time zone.
fn warn_unknown_time_zone(warned: &AtomicBool, name: &str, detail: &str) {
    if warned.swap(true, Ordering::Relaxed) {
        return;
    }
    tracing::warn!(
        timezone = %name,
        %detail,
        "cannot resolve the configured time zone; falling back to the system time zone"
    );
}

/// Return the next periodic-reboot deadline, kept representable.
///
/// The validated range is at most 30 days, but a directly built daemon may hold
/// any `i64`; `checked_add` falls back to the 30-day ceiling instead of `now`,
/// so an out-of-range interval is late rather than due every cycle.
fn scheduled_deadline(now: Instant, secs: i64) -> Instant {
    let secs = u64::try_from(secs).unwrap_or(0);
    now.checked_add(Duration::from_secs(secs))
        .or_else(|| now.checked_add(MAX_SCHEDULED_INTERVAL))
        .unwrap_or(now)
}

/// Return the probe timeout, kept positive for a directly built daemon.
fn probe_timeout(config: &Config) -> Duration {
    let secs = u64::try_from(config.daemon.probe_timeout_secs).unwrap_or(1);
    Duration::from_secs(secs.max(1))
}

/// Return the configured modem port.
fn modem_port(config: &Config) -> u16 {
    config.modem.port
}

/// Build the report of a cycle that the link stopped.
fn skipped_report(at: SystemTime) -> CheckReport {
    CheckReport {
        at,
        ok: false,
        steps: Steps {
            link: StepState::Down,
            modem: StepState::Skipped,
            wan: StepState::Skipped,
            sites: StepState::Skipped,
        },
    }
}

/// Build the report of a cycle that the modem stopped.
fn modem_report(at: SystemTime) -> CheckReport {
    CheckReport {
        at,
        ok: false,
        steps: Steps {
            link: StepState::Up,
            modem: StepState::Failed,
            wan: StepState::Skipped,
            sites: StepState::Skipped,
        },
    }
}

/// Build the report of a cycle that a WAN transport error stopped.
fn wan_report(at: SystemTime) -> CheckReport {
    CheckReport {
        at,
        ok: false,
        steps: Steps {
            link: StepState::Up,
            modem: StepState::Ok,
            wan: StepState::Failed,
            sites: StepState::Skipped,
        },
    }
}

/// Build the report of a cycle that a probe error stopped.
fn probe_report(at: SystemTime, wan: WanOutcome) -> CheckReport {
    CheckReport {
        at,
        ok: false,
        steps: Steps {
            link: StepState::Up,
            modem: StepState::Ok,
            wan: step_state(wan),
            sites: StepState::Skipped,
        },
    }
}

/// Build the report of a cycle that ran every step.
#[expect(
    clippy::too_many_arguments,
    reason = "the four values of a completed report are its whole input"
)]
fn complete_report(
    at: SystemTime,
    wan: WanOutcome,
    sites: bool,
    outcome: LadderOutcome,
) -> CheckReport {
    CheckReport {
        at,
        ok: outcome == LadderOutcome::Success,
        steps: Steps {
            link: StepState::Up,
            modem: StepState::Ok,
            wan: step_state(wan),
            sites: if sites {
                StepState::Ok
            } else {
                StepState::Failed
            },
        },
    }
}

/// Map one WAN outcome to its step state.
fn step_state(wan: WanOutcome) -> StepState {
    match wan {
        WanOutcome::Up => StepState::Up,
        WanOutcome::Down => StepState::Down,
        WanOutcome::Unknown | WanOutcome::TransportError => StepState::Unknown,
    }
}

impl From<WanOutcome> for WanState {
    fn from(outcome: WanOutcome) -> Self {
        match outcome {
            WanOutcome::Up => Self::Up,
            WanOutcome::Down => Self::Down,
            WanOutcome::Unknown | WanOutcome::TransportError => Self::Unknown,
        }
    }
}

#[cfg(test)]
mod tests;

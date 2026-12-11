// SPDX-License-Identifier: MIT

//! Functional tests for the daemon cycle.
//!
//! Every scenario runs on paused time with a scripted client and a scripted
//! probe set. A reboot is counted on the fake and never executed; no test opens
//! a socket or names a live host (`DESIGN.md` §15.4).

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use sagemcom_api::{ApiError, BoxFuture, WanStats, WanStatus};
use sagemcom_daemon::cli::ExitStatus;
use sagemcom_daemon::client::ModemClient;
use sagemcom_daemon::config::DaemonConfig;
use sagemcom_daemon::daemon::Daemon;
use sagemcom_daemon::probes::{LinkStatus, ProbeError, Probes};
use sagemcom_daemon::state::RebootReason;
use tokio::sync::watch;
use tokio::time::Instant;

/// Hold the calls that one fake client saw.
#[derive(Debug, Default)]
struct Counts {
    /// Count the `login` calls.
    logins: u32,
    /// Count the `logout` calls.
    logouts: u32,
    /// Count the `wan_status` calls.
    wan_calls: u32,
    /// Count the `reboot` calls.
    reboots: u32,
}

/// Script one response of a fake.
#[derive(Debug)]
enum Script<T> {
    /// Return the value at once.
    Return(T),
    /// Never resolve, so a shutdown path must cancel it.
    Pending,
}

/// Record each modem call and replay the scripted results.
#[derive(Debug)]
struct FakeClient {
    /// Hold the shared call counters.
    counts: Arc<Mutex<Counts>>,
    /// Hold the scripted login results.
    login_scripts: VecDeque<Script<Result<(), ApiError>>>,
    /// Hold the scripted logout results.
    logout_scripts: VecDeque<Script<Result<(), ApiError>>>,
    /// Hold the scripted WAN results.
    wan_scripts: VecDeque<Script<Result<WanStatus, ApiError>>>,
}

impl ModemClient for FakeClient {
    fn login(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            increment(&self.counts, |counts| counts.logins += 1);
            resolve(self.login_scripts.pop_front(), Ok(())).await
        })
    }

    fn logout(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            increment(&self.counts, |counts| counts.logouts += 1);
            resolve(self.logout_scripts.pop_front(), Ok(())).await
        })
    }

    fn wan_status(&mut self) -> BoxFuture<'_, Result<WanStatus, ApiError>> {
        Box::pin(async move {
            increment(&self.counts, |counts| counts.wan_calls += 1);
            resolve(self.wan_scripts.pop_front(), Ok(wan_up())).await
        })
    }

    fn reboot(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            increment(&self.counts, |counts| counts.reboots += 1);
            Ok(())
        })
    }
}

/// Hold the calls that one fake probe set saw.
#[derive(Debug, Default)]
struct ProbeCounts {
    /// Count the link probes.
    links: u32,
    /// Count the modem probes.
    modems: u32,
    /// Count the site probes.
    sites: u32,
}

/// Script the three probe results.
#[derive(Debug, Clone)]
struct ProbePlan {
    /// Report the link result.
    link: LinkStatus,
    /// Report the modem result.
    modem: bool,
    /// Wait before the modem result.
    modem_delay: Option<Duration>,
    /// Report the site result.
    sites: Result<bool, ProbeError>,
}

/// Record each probe call and replay the scripted results.
#[derive(Debug)]
struct FakeProbes {
    /// Hold the shared probe counters.
    counts: Arc<Mutex<ProbeCounts>>,
    /// Hold the scripted results.
    plan: ProbePlan,
}

impl Probes for FakeProbes {
    fn link(&self, _interface: &str) -> Result<LinkStatus, ProbeError> {
        increment_probes(&self.counts, |counts| counts.links += 1);
        Ok(self.plan.link)
    }

    fn modem<'a>(&'a self, _host: &'a str, _port: u16, _timeout: Duration) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            increment_probes(&self.counts, |counts| counts.modems += 1);
            if let Some(delay) = self.plan.modem_delay {
                tokio::time::sleep(delay).await;
            }
            self.plan.modem
        })
    }

    fn sites<'a>(
        &'a self,
        _sites: &'a [String],
        _timeout: Duration,
    ) -> BoxFuture<'a, Result<bool, ProbeError>> {
        Box::pin(async move {
            increment_probes(&self.counts, |counts| counts.sites += 1);
            self.plan.sites.clone()
        })
    }
}

/// Return the scripted value, or wait when the script is pending.
async fn resolve<T>(script: Option<Script<T>>, fallback: T) -> T {
    match script.unwrap_or(Script::Return(fallback)) {
        Script::Return(value) => value,
        Script::Pending => std::future::pending().await,
    }
}

/// Lock one shared counter set, aborting on a poisoned lock.
#[expect(clippy::expect_used, reason = "a poisoned test lock is a bug")]
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("the test counter lock is not poisoned")
}

/// Apply one counter update under the shared lock.
fn increment(counts: &Mutex<Counts>, update: impl FnOnce(&mut Counts)) {
    update(&mut lock(counts));
}

/// Apply one probe-counter update under the shared lock.
fn increment_probes(counts: &Mutex<ProbeCounts>, update: impl FnOnce(&mut ProbeCounts)) {
    update(&mut lock(counts));
}

/// Build a fake client and the handle that reads its counters.
fn client() -> (FakeClient, Arc<Mutex<Counts>>) {
    let counts = Arc::new(Mutex::new(Counts::default()));
    let client = FakeClient {
        counts: Arc::clone(&counts),
        login_scripts: VecDeque::new(),
        logout_scripts: VecDeque::new(),
        wan_scripts: VecDeque::new(),
    };
    (client, counts)
}

/// Build a fake probe set and the handle that reads its counters.
fn probes(plan: ProbePlan) -> (FakeProbes, Arc<Mutex<ProbeCounts>>) {
    let counts = Arc::new(Mutex::new(ProbeCounts::default()));
    let probes = FakeProbes {
        counts: Arc::clone(&counts),
        plan,
    };
    (probes, counts)
}

/// Build a valid configuration with a one-second interval.
fn config(failure_threshold: i64, cooldown_secs: i64, max_reboots: i64) -> DaemonConfig {
    let mut config = DaemonConfig::default();
    config.daemon.interval_secs = 1;
    config.daemon.failure_threshold = failure_threshold;
    config.daemon.reboot_cooldown_secs = cooldown_secs;
    config.daemon.max_reboots_per_day = max_reboots;
    "modem.invalid".clone_into(&mut config.modem.host);
    config
}

/// Build a configuration whose periodic timer is armed.
fn scheduled_config(scheduled_reboot_secs: i64, max_reboots: i64) -> DaemonConfig {
    let mut config = config(5, 1_800, max_reboots);
    config.daemon.scheduled_reboot_secs = scheduled_reboot_secs;
    config
}

/// Return a WAN status of up.
fn wan_up() -> WanStatus {
    wan_status("UP")
}

/// Return a WAN status of down.
fn wan_down() -> WanStatus {
    wan_status("DOWN")
}

/// Return a WAN status with one fixed value.
fn wan_status(status: &str) -> WanStatus {
    WanStatus {
        status: status.to_owned(),
        ifname: None,
        last_change_secs: None,
        ipv4: Vec::new(),
        ipv6: Vec::new(),
        ipv6_prefixes: Vec::new(),
        stats: WanStats::default(),
    }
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

/// Return the recorded reboots.
fn reboots(counts: &Mutex<Counts>) -> u32 {
    lock(counts).reboots
}

/// Return the recorded WAN calls.
fn wan_calls(counts: &Mutex<Counts>) -> u32 {
    lock(counts).wan_calls
}

/// Return the recorded logins.
fn logins(counts: &Mutex<Counts>) -> u32 {
    lock(counts).logins
}

/// Return the recorded logouts.
fn logouts(counts: &Mutex<Counts>) -> u32 {
    lock(counts).logouts
}

/// Return the recorded modem probes.
fn modem_calls(counts: &Mutex<ProbeCounts>) -> u32 {
    lock(counts).modems
}

/// Return the recorded link probes.
fn link_calls(counts: &Mutex<ProbeCounts>) -> u32 {
    lock(counts).links
}

#[tokio::test(start_paused = true)]
async fn daemon_no_reboot_on_link_down() {
    // Arrange — a down link with a threshold of one.
    let (client, counts) = client();
    let (probes, probe_counts) = probes(ProbePlan {
        link: LinkStatus::Down,
        modem: true,
        modem_delay: None,
        sites: Ok(true),
    });
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, probes, config(1, 60, 12), daemon),
        shutdown,
        3_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — four skipped cycles make no reboot and no modem call.
    assert_eq!(
        (
            status,
            reboots(&counts),
            link_calls(&probe_counts),
            modem_calls(&probe_counts)
        ),
        (ExitStatus::Success, 0, 4, 0)
    );
}

#[tokio::test(start_paused = true)]
async fn daemon_reboot_after_threshold() {
    // Arrange — the modem does not answer and the threshold is three.
    let (client, counts) = client();
    let (probes, probe_counts) = probes(ProbePlan {
        link: LinkStatus::Up,
        modem: false,
        modem_delay: None,
        sites: Ok(true),
    });
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, probes, config(3, 60, 12), daemon),
        shutdown,
        2_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — exactly one reboot on the third failure.
    assert_eq!(
        (status, reboots(&counts), modem_calls(&probe_counts)),
        (ExitStatus::Success, 1, 3)
    );
}

#[tokio::test(start_paused = true)]
async fn daemon_cooldown() {
    // Arrange — every cycle fails during one long cooldown.
    let (client, counts) = client();
    let (probes, probe_counts) = probes(ProbePlan {
        link: LinkStatus::Up,
        modem: false,
        modem_delay: None,
        sites: Ok(true),
    });
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, probes, config(1, 1_800, 12), daemon),
        shutdown,
        5_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — six cycles, one reboot; the rest are suppressed.
    assert_eq!(
        (status, reboots(&counts), modem_calls(&probe_counts)),
        (ExitStatus::Success, 1, 6)
    );
}

#[tokio::test(start_paused = true)]
async fn daemon_cap() {
    // Arrange — a zero cooldown lets each failure reach the policy again.
    let (client, counts) = client();
    let (probes, probe_counts) = probes(ProbePlan {
        link: LinkStatus::Up,
        modem: false,
        modem_delay: None,
        sites: Ok(true),
    });
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, probes, config(1, 0, 12), daemon),
        shutdown,
        14_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — fifteen failures make twelve reboots; the thirteenth is refused.
    assert_eq!(
        (status, reboots(&counts), modem_calls(&probe_counts)),
        (ExitStatus::Success, 12, 15)
    );
}

#[tokio::test(start_paused = true)]
async fn daemon_no_overlap() {
    // Arrange — one modem probe takes three seconds, longer than the interval.
    let (client, counts) = client();
    let (probes, probe_counts) = probes(ProbePlan {
        link: LinkStatus::Up,
        modem: true,
        modem_delay: Some(Duration::from_secs(3)),
        sites: Ok(true),
    });
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, probes, config(5, 60, 12), daemon),
        shutdown,
        2_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — the slow cycle is awaited inline, so the extra ticks are coalesced.
    assert_eq!(
        (
            status,
            reboots(&counts),
            modem_calls(&probe_counts),
            wan_calls(&counts)
        ),
        (ExitStatus::Success, 0, 1, 0)
    );
}

#[tokio::test(start_paused = true)]
async fn daemon_shutdown_within_deadline() {
    // Arrange — the logout never answers.
    let (mut client, counts) = client();
    client.logout_scripts.push_back(Script::Pending);
    let (probes, _probe_counts) = probes(ProbePlan {
        link: LinkStatus::Up,
        modem: true,
        modem_delay: None,
        sites: Ok(true),
    });
    let (shutdown, daemon) = shutdown_pair();
    let started = Instant::now();

    // Act
    let status = run_for(
        Daemon::new(client, probes, config(5, 60, 12), daemon),
        shutdown,
        100,
    )
    .await
    .expect("the shutdown trigger must fire");
    let elapsed = started.elapsed();

    // Assert — the logout cap fires inside the shutdown deadline.
    assert_eq!(
        (status, logouts(&counts), elapsed <= Duration::from_secs(8)),
        (ExitStatus::Success, 1, true)
    );
}

#[tokio::test(start_paused = true)]
async fn daemon_scheduled_reboot() {
    // Arrange — a healthy link and modem with a one-second timer.
    let (client, counts) = client();
    let (probes, _probe_counts) = probes(ProbePlan {
        link: LinkStatus::Up,
        modem: true,
        modem_delay: None,
        sites: Ok(true),
    });
    let (shutdown, daemon) = shutdown_pair();
    let daemon = Daemon::new(client, probes, scheduled_config(1, 12), daemon);
    let shared = daemon.shared();

    // Act
    let status = run_for(daemon, shutdown, 3_500)
        .await
        .expect("the daemon must stay up until the trigger");

    // Assert — the timer fires once a second and records its reason.
    assert_eq!((status, reboots(&counts)), (ExitStatus::Success, 3));
    assert_eq!(
        shared
            .status_snapshot()
            .last_reboot
            .map(|record| record.reason),
        Some(RebootReason::Scheduled)
    );
}

#[tokio::test(start_paused = true)]
async fn daemon_scheduled_reboot_disabled() {
    // Arrange — the default zero interval leaves the timer off.
    let (client, counts) = client();
    let (probes, _probe_counts) = probes(ProbePlan {
        link: LinkStatus::Up,
        modem: true,
        modem_delay: None,
        sites: Ok(true),
    });
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, probes, config(5, 1_800, 12), daemon),
        shutdown,
        3_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — no scheduled reboot is sent.
    assert_eq!((status, reboots(&counts)), (ExitStatus::Success, 0));
}

#[tokio::test(start_paused = true)]
async fn daemon_scheduled_reboot_cap() {
    // Arrange — a one-second timer with a rolling cap of two.
    let (client, counts) = client();
    let (probes, _probe_counts) = probes(ProbePlan {
        link: LinkStatus::Up,
        modem: true,
        modem_delay: None,
        sites: Ok(true),
    });
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, probes, scheduled_config(1, 2), daemon),
        shutdown,
        4_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — the cap stops the third and later timer fires.
    assert_eq!((status, reboots(&counts)), (ExitStatus::Success, 2));
}

#[tokio::test(start_paused = true)]
async fn daemon_relogin_does_not_reset_threshold() {
    // Arrange — two failures, one auth cycle, then the third failure.
    let (mut client, counts) = client();
    client.wan_scripts.push_back(Script::Return(Ok(wan_down())));
    client
        .wan_scripts
        .push_back(Script::Return(Err(ApiError::Authentication(
            "expired".to_owned(),
        ))));
    client.wan_scripts.push_back(Script::Return(Ok(wan_down())));
    client.wan_scripts.push_back(Script::Return(Ok(wan_down())));
    let (probes, probe_counts) = probes(ProbePlan {
        link: LinkStatus::Up,
        modem: true,
        modem_delay: None,
        sites: Ok(true),
    });
    let (shutdown, daemon) = shutdown_pair();

    // Act
    let status = run_for(
        Daemon::new(client, probes, config(3, 60, 12), daemon),
        shutdown,
        3_500,
    )
    .await
    .expect("the daemon must stay up until the trigger");

    // Assert — the re-login neither counts a failure nor resets the counter.
    assert_eq!(
        (
            status,
            reboots(&counts),
            logins(&counts),
            wan_calls(&counts),
            modem_calls(&probe_counts)
        ),
        (ExitStatus::Success, 1, 2, 4, 4)
    );
}

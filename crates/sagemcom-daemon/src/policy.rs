// SPDX-License-Identifier: MIT

//! Decide when a reboot is allowed.
//!
//! [`decide`] is pure: it reads the [`Instant`] values the caller supplies and
//! performs no I/O. The policy is in memory, so a daemon restart clears the
//! rolling window, which is the safe direction (`DESIGN.md` §10.3).

use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

/// Set the rolling window over which the reboot cap counts (`DESIGN.md` §10.3).
pub const CAP_WINDOW: Duration = Duration::from_secs(CAP_WINDOW_SECS);

/// Set the rolling window in whole seconds, shared with the Kani mirror.
const CAP_WINDOW_SECS: u64 = 24 * 60 * 60;

/// Report the policy decision for one cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Report that no reboot is due.
    None,
    /// Report that a reboot is allowed.
    Reboot,
    /// Report that the cooldown suppresses the reboot.
    SkipCooldown,
    /// Report that the rolling cap suppresses the reboot.
    SkipCap,
}

/// Hold the policy values that come from the validated configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolicyConfig {
    /// Set the consecutive failures that trigger a reboot.
    pub failure_threshold: u32,
    /// Set the time after a reboot that suppresses another one.
    pub cooldown: Duration,
    /// Set the reboots allowed inside one rolling window.
    pub max_reboots: u32,
}

/// Hold the failures and reboots that one daemon observed.
#[derive(Debug, Default)]
pub struct Policy {
    /// Count the consecutive failures.
    consecutive_failures: u32,
    /// Hold the instant until which a reboot is suppressed.
    cooldown_until: Option<Instant>,
    /// Hold the reboot instants inside the rolling window.
    reboot_times: VecDeque<Instant>,
}

impl Policy {
    /// Build an empty policy with no failures, no cooldown and no reboots.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one failed cycle.
    ///
    /// A failure during the cooldown is logged but not counted, so a fault
    /// that the reboot cannot fix cannot use up the cooldown (`DESIGN.md`
    /// §10.3).
    pub fn record_failure(&mut self, now: Instant) {
        if self.is_cooling(now) {
            tracing::debug!(
                cooldown_remaining_secs = self.cooldown_remaining(now).as_secs(),
                "a failure during the cooldown is not counted"
            );
            return;
        }
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
    }

    /// Record one successful cycle.
    ///
    /// The counter resets; the cooldown is deliberately left untouched,
    /// because it protects the modem even when a probe succeeds early
    /// (`DESIGN.md` §10.3).
    pub fn record_success(&mut self) {
        self.consecutive_failures = 0;
    }

    /// Record one completed reboot and start the cooldown.
    pub fn record_reboot(&mut self, now: Instant, cfg: &PolicyConfig) {
        self.reboot_times.push_back(now);
        self.prune(now);
        self.consecutive_failures = 0;
        self.cooldown_until = Some(cooldown_deadline(now, cfg.cooldown));
    }

    /// Record one manual reboot unless the rolling cap refuses it.
    ///
    /// A manual reboot bypasses the threshold and the cooldown, but it is
    /// still recorded and still refused at the cap (`DESIGN.md` §10.2-§10.3).
    pub fn request_manual(&mut self, now: Instant, cfg: &PolicyConfig) -> bool {
        let accepted = self.request_bypassing_gate(now, cfg);
        if !accepted {
            tracing::warn!(
                max_reboots = cfg.max_reboots,
                "a manual reboot is refused by the rolling cap"
            );
        }
        accepted
    }

    /// Record one periodic reboot unless the rolling cap refuses it.
    ///
    /// The periodic timer bypasses the threshold and the cooldown like a manual
    /// reboot, and it is recorded in the same window and refused at the cap
    /// (`DESIGN.md` §10.3). A refusal is logged.
    pub fn request_scheduled(&mut self, now: Instant, cfg: &PolicyConfig) -> bool {
        let accepted = self.request_bypassing_gate(now, cfg);
        if !accepted {
            tracing::warn!(
                max_reboots = cfg.max_reboots,
                "a scheduled reboot is refused by the rolling cap"
            );
        }
        accepted
    }

    /// Record one reboot that ignores the threshold and the cooldown.
    fn request_bypassing_gate(&mut self, now: Instant, cfg: &PolicyConfig) -> bool {
        self.prune(now);
        if self.reboot_count(now) >= cap_count(cfg) {
            return false;
        }
        self.reboot_times.push_back(now);
        self.consecutive_failures = 0;
        self.cooldown_until = Some(cooldown_deadline(now, cfg.cooldown));
        true
    }

    /// Return the failures that the last counted cycle left.
    #[must_use]
    pub(crate) fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures
    }

    /// Return whether the cooldown still suppresses a reboot.
    #[must_use]
    pub(crate) fn is_cooling(&self, now: Instant) -> bool {
        self.cooldown_until.is_some_and(|until| now < until)
    }

    /// Return the reboots inside the rolling window.
    #[must_use]
    pub(crate) fn reboot_count(&self, now: Instant) -> usize {
        self.reboot_times
            .iter()
            .filter(|time| now.saturating_duration_since(**time) < CAP_WINDOW)
            .count()
    }

    /// Return the time the cooldown has left.
    #[must_use]
    pub(crate) fn cooldown_remaining(&self, now: Instant) -> Duration {
        self.cooldown_until
            .map_or(Duration::ZERO, |until| until.saturating_duration_since(now))
    }

    /// Drop the reboots that have left the rolling window.
    fn prune(&mut self, now: Instant) {
        loop {
            let expired = self
                .reboot_times
                .front()
                .is_some_and(|oldest| now.saturating_duration_since(*oldest) >= CAP_WINDOW);
            if !expired {
                break;
            }
            let _dropped = self.reboot_times.pop_front();
        }
    }
}

/// Return the decision for one cycle.
///
/// The order is fixed: below the threshold nothing happens; at the cap the
/// reboot is refused even when the threshold is met; during the cooldown it is
/// suppressed; otherwise it is allowed (`DESIGN.md` §10.3).
#[must_use]
pub fn decide(now: Instant, state: &Policy, cfg: &PolicyConfig) -> Decision {
    decide_from(
        state.consecutive_failures,
        state.reboot_count(now),
        state.is_cooling(now),
        cfg,
    )
}

/// Return the decision from the four values that decide it.
///
/// [`decide`] and the `kani` mirror both call this function, so the proof and
/// production share one rule order and cannot drift (`DESIGN.md` §10.3, §15.2).
#[expect(
    clippy::too_many_arguments,
    reason = "the four values that decide one cycle are the whole input"
)]
fn decide_from(
    failures: u32,
    recent_reboots: usize,
    cooling: bool,
    cfg: &PolicyConfig,
) -> Decision {
    if failures < cfg.failure_threshold {
        return Decision::None;
    }
    if recent_reboots >= cap_count(cfg) {
        return Decision::SkipCap;
    }
    if cooling {
        return Decision::SkipCooldown;
    }
    Decision::Reboot
}

/// Return the cap as a count.
pub(crate) fn cap_count(cfg: &PolicyConfig) -> usize {
    usize::try_from(cfg.max_reboots).unwrap_or(usize::MAX)
}

/// Return the cooldown deadline, kept representable for any duration.
///
/// A cooldown that overflows the clock falls back to the 24 h cap window, so an
/// absurd configured value still suppresses a reboot instead of disabling the
/// cooldown (`DESIGN.md` §10.3).
fn cooldown_deadline(now: Instant, cooldown: Duration) -> Instant {
    now.checked_add(cooldown)
        .or_else(|| now.checked_add(CAP_WINDOW))
        .unwrap_or(now)
}

/// Return the reboots inside the rolling window, from whole seconds.
///
/// This is the `kani` mirror of [`Policy::reboot_count`], shared with
/// [`decide_secs`] so the harness and the mirror count the same way
/// (`DESIGN.md` §15.2).
#[cfg(kani)]
#[must_use]
pub(crate) fn recent_secs(now: u64, reboot_secs: &[u64]) -> usize {
    reboot_secs
        .iter()
        .filter(|then| now.saturating_sub(**then) < CAP_WINDOW_SECS)
        .count()
}

/// Return the decision from whole seconds, for the Kani harness.
///
/// This mirrors [`decide`] without a clock: the harness supplies the seconds
/// and the reboot instants, and this function derives the same
/// `recent_reboots` and `cooling` values as [`decide`] before calling
/// [`decide_from`] (`DESIGN.md` §10.3, §15.2).
#[cfg(kani)]
#[must_use]
pub(crate) fn decide_secs(
    now: u64,
    failures: u32,
    cooldown_until: Option<u64>,
    reboot_secs: &[u64],
    cfg: &PolicyConfig,
) -> Decision {
    let recent_reboots = recent_secs(now, reboot_secs);
    let cooling = cooldown_until.is_some_and(|until| now < until);
    decide_from(failures, recent_reboots, cooling, cfg)
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: MIT

//! Unit tests for the pure reboot policy.
//!
//! Each test names one rule from `DESIGN.md` §10.2-§10.3. The policy reads only
//! the instants the test supplies, so every case is a plain value.

use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

use super::{CAP_WINDOW, Decision, Policy, PolicyConfig, decide};

/// Return the default test configuration.
fn cfg() -> PolicyConfig {
    PolicyConfig {
        failure_threshold: 5,
        cooldown: Duration::from_secs(60),
        max_reboots: 12,
    }
}

/// Return a configuration with a one-failure threshold and no cooldown.
fn burst_cfg() -> PolicyConfig {
    PolicyConfig {
        failure_threshold: 1,
        cooldown: Duration::ZERO,
        max_reboots: 12,
    }
}

#[test]
fn policy_threshold_reboot() {
    // Arrange — one failure below a threshold of three, then one at it.
    let now = Instant::now();
    let cfg = PolicyConfig {
        failure_threshold: 3,
        ..cfg()
    };
    let mut policy = Policy::new();
    (0..2).for_each(|_| policy.record_failure(now));

    // Act
    let below = decide(now, &policy, &cfg);
    policy.record_failure(now);
    let at = decide(now, &policy, &cfg);

    // Assert
    assert_eq!((below, at), (Decision::None, Decision::Reboot));
}

#[test]
fn policy_cooldown_freeze() {
    // Arrange — a reboot starts the cooldown, then three failures arrive.
    let now = Instant::now();
    let cfg = cfg();
    let mut policy = Policy::new();
    policy.record_reboot(now, &cfg);

    // Act — three failures arrive one second after the reboot.
    let cooling_now = now + Duration::from_secs(1);
    (0..3).for_each(|_| policy.record_failure(cooling_now));

    // Assert — cooling failures are logged, not counted.
    assert_eq!(
        (
            policy.consecutive_failures(),
            policy.is_cooling(cooling_now)
        ),
        (0, true)
    );
}

#[test]
fn test_policy_cooldown_not_extended() {
    // Arrange — the reboot at start fixes the deadline at start + 60 s.
    let start = Instant::now();
    let cfg = PolicyConfig {
        failure_threshold: 1,
        cooldown: Duration::from_secs(60),
        max_reboots: 12,
    };
    let mut policy = Policy::new();
    policy.record_reboot(start, &cfg);

    // Act — a later failure during the cooldown must not move the deadline.
    policy.record_failure(start + Duration::from_secs(30));

    // Assert
    assert_eq!(
        (
            policy.is_cooling(start + Duration::from_secs(59)),
            policy.is_cooling(start + Duration::from_secs(60))
        ),
        (true, false)
    );
}

#[test]
fn test_policy_huge_cooldown_still_cools() {
    // Arrange — a cooldown the clock cannot represent.
    let now = Instant::now();
    let cfg = PolicyConfig {
        cooldown: Duration::MAX,
        ..cfg()
    };
    let mut policy = Policy::new();

    // Act
    policy.record_reboot(now, &cfg);

    // Assert — the deadline falls back to the 24 h cap window, not to `now`.
    assert_eq!(
        (
            policy.is_cooling(now + Duration::from_secs(23 * 3_600)),
            policy.is_cooling(now + CAP_WINDOW)
        ),
        (true, false)
    );
}

#[test]
fn policy_cap_refuses() {
    // Arrange — twelve reboots fill the rolling cap.
    let start = Instant::now();
    let cfg = burst_cfg();
    let mut policy = Policy::new();
    (0..12).for_each(|index| policy.record_reboot(start + Duration::from_secs(index), &cfg));
    let now = start + Duration::from_secs(12);

    // Act
    policy.record_failure(now);
    let decision = decide(now, &policy, &cfg);

    // Assert
    assert_eq!(
        (policy.reboot_count(now), decision),
        (12, Decision::SkipCap)
    );
}

#[test]
fn test_policy_cap_prunes_older_than_24h() {
    // Arrange — one reboot at the start of the rolling window.
    let start = Instant::now();
    let cfg = burst_cfg();
    let mut policy = Policy::new();
    policy.record_reboot(start, &cfg);

    // Act — a manual reboot 25 h later must prune the expired entry first.
    let later = start + Duration::from_secs(25 * 3_600);
    let accepted = policy.request_manual(later, &cfg);

    // Assert — only the new reboot remains, so the window is not over-filled.
    assert_eq!((accepted, policy.reboot_times.len()), (true, 1));
}

#[test]
fn policy_manual_bypasses_threshold() {
    // Arrange — no failures have been recorded.
    let now = Instant::now();
    let cfg = cfg();
    let mut policy = Policy::new();

    // Act
    let accepted = policy.request_manual(now, &cfg);

    // Assert
    assert_eq!(
        (
            accepted,
            policy.reboot_count(now),
            policy.is_cooling(now),
            policy.consecutive_failures()
        ),
        (true, 1, true, 0)
    );
}

#[test]
fn policy_manual_at_cap_refused() {
    // Arrange — twelve recorded reboots fill the rolling cap.
    let start = Instant::now();
    let cfg = burst_cfg();
    let mut policy = Policy::new();
    (0..12).for_each(|index| policy.record_reboot(start + Duration::from_secs(index), &cfg));
    let now = start + Duration::from_secs(12);

    // Act
    let accepted = policy.request_manual(now, &cfg);

    // Assert
    assert_eq!((accepted, policy.reboot_count(now)), (false, 12));
}

#[test]
fn policy_success_resets_counter_but_not_cooldown() {
    // Arrange — a cooling policy that already holds three failures.
    let start = Instant::now();
    let mut policy = Policy {
        consecutive_failures: 3,
        cooldown_until: Some(start + Duration::from_secs(60)),
        reboot_times: VecDeque::new(),
    };

    // Act
    policy.record_success();

    // Assert
    assert_eq!(
        (policy.consecutive_failures(), policy.is_cooling(start)),
        (0, true)
    );
}

#[test]
fn test_policy_decide_returns_skipcooldown_at_threshold_while_cooling() {
    // Arrange — the threshold is met while the cooldown is still active.
    let now = Instant::now();
    let cfg = cfg();
    let policy = Policy {
        consecutive_failures: 5,
        cooldown_until: Some(now + Duration::from_secs(60)),
        reboot_times: VecDeque::new(),
    };

    // Act
    let decision = decide(now, &policy, &cfg);

    // Assert
    assert_eq!(decision, Decision::SkipCooldown);
}

#[test]
fn test_policy_scheduled_bypasses_cooldown() {
    // Arrange — a reboot starts the cooldown, then the timer fires inside it.
    let start = Instant::now();
    let cfg = cfg();
    let mut policy = Policy::new();
    policy.record_reboot(start, &cfg);
    let due = start + Duration::from_secs(1);

    // Act
    let accepted = policy.request_scheduled(due, &cfg);

    // Assert — the schedule ignores the cooldown but records the reboot.
    assert_eq!(
        (
            accepted,
            policy.reboot_count(due),
            policy.is_cooling(due),
            policy.consecutive_failures()
        ),
        (true, 2, true, 0)
    );
}

#[test]
fn test_policy_scheduled_at_cap_refused() {
    // Arrange — twelve recorded reboots fill the rolling cap.
    let start = Instant::now();
    let cfg = burst_cfg();
    let mut policy = Policy::new();
    (0..12).for_each(|index| policy.record_reboot(start + Duration::from_secs(index), &cfg));
    let now = start + Duration::from_secs(12);

    // Act
    let accepted = policy.request_scheduled(now, &cfg);

    // Assert
    assert_eq!((accepted, policy.reboot_count(now)), (false, 12));
}

#[test]
fn test_policy_scheduled_records_reboot_and_starts_cooldown() {
    // Arrange — no failures and no prior reboot.
    let now = Instant::now();
    let cfg = cfg();
    let mut policy = Policy::new();

    // Act
    let accepted = policy.request_scheduled(now, &cfg);

    // Assert
    assert_eq!(
        (
            accepted,
            policy.reboot_count(now),
            policy.is_cooling(now),
            policy.consecutive_failures()
        ),
        (true, 1, true, 0)
    );
}

#[test]
fn policy_totality() {
    // Arrange — every small combination of threshold, failures, cooldown and
    // recent reboots, against a cap of two.
    let now = Instant::now();
    let cases: Vec<(u32, u32, bool, usize)> = (0..=3_u32)
        .flat_map(|threshold| {
            (0..=3_u32).flat_map(move |failures| {
                [false, true].into_iter().flat_map(move |cooling| {
                    (0..=2_usize).map(move |reboots| (threshold, failures, cooling, reboots))
                })
            })
        })
        .collect();

    // Act
    let decisions: Vec<Decision> = cases
        .iter()
        .map(|&(threshold, failures, cooling, reboots)| {
            let cfg = PolicyConfig {
                failure_threshold: threshold,
                max_reboots: 2,
                ..cfg()
            };
            let policy = Policy {
                consecutive_failures: failures,
                cooldown_until: cooling.then(|| now + Duration::from_secs(60)),
                reboot_times: (0..reboots).map(|_reboot| now).collect(),
            };
            decide(now, &policy, &cfg)
        })
        .collect();

    // Assert — the order is threshold, then cap, then cooldown, then reboot, so
    // a state that is both cooling and at the cap reports `SkipCap`.
    for (&(threshold, failures, cooling, reboots), observed) in cases.iter().zip(&decisions) {
        let expected = if failures < threshold {
            Decision::None
        } else if reboots >= 2 {
            Decision::SkipCap
        } else if cooling {
            Decision::SkipCooldown
        } else {
            Decision::Reboot
        };
        assert_eq!(
            *observed, expected,
            "threshold {threshold}, failures {failures}, cooling {cooling}, reboots {reboots}"
        );
    }
}

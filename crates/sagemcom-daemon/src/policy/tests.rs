// SPDX-License-Identifier: MIT

//! Unit tests for the pure reboot policy.
//!
//! Each test names one rule from `DESIGN.md` §10.2-§10.3. The policy reads only
//! the instants the test supplies, so every case is a plain value.

use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

use super::{Decision, Policy, PolicyConfig, decide};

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
    (0..2).for_each(|_| policy.record_failure(now, &cfg));

    // Act
    let below = decide(now, &policy, &cfg);
    policy.record_failure(now, &cfg);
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
    (0..3).for_each(|_| policy.record_failure(cooling_now, &cfg));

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
    policy.record_failure(start + Duration::from_secs(30), &cfg);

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
fn policy_cap_refuses() {
    // Arrange — twelve reboots fill the rolling cap.
    let start = Instant::now();
    let cfg = burst_cfg();
    let mut policy = Policy::new();
    (0..12).for_each(|index| policy.record_reboot(start + Duration::from_secs(index), &cfg));
    let now = start + Duration::from_secs(12);

    // Act
    policy.record_failure(now, &cfg);
    let decision = decide(now, &policy, &cfg);

    // Assert
    assert_eq!(
        (policy.reboot_count(now), decision),
        (12, Decision::SkipCap)
    );
}

#[test]
fn test_policy_cap_prunes_older_than_24h() {
    // Arrange — one reboot is 25 h old; eleven are 23 h old.
    let start = Instant::now();
    let cfg = burst_cfg();
    let mut policy = Policy::new();
    policy.record_reboot(start, &cfg);
    (0..11).for_each(|index| {
        policy.record_reboot(start + Duration::from_secs(7_200 + index), &cfg);
    });
    let now = start + Duration::from_secs(25 * 3_600);

    // Act
    policy.record_failure(now, &cfg);
    let decision = decide(now, &policy, &cfg);

    // Assert — the expired reboot is pruned, so the cap allows another one.
    assert_eq!((policy.reboot_count(now), decision), (11, Decision::Reboot));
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
fn policy_link_down_changes_nothing() {
    // Arrange — a skipped cycle calls no policy method.
    let now = Instant::now();
    let cfg = burst_cfg();
    let policy = Policy::new();

    // Act
    let decision = decide(now, &policy, &cfg);

    // Assert — with a threshold of one, any counted failure would allow a reboot.
    assert_eq!(
        (
            decision,
            policy.consecutive_failures(),
            policy.reboot_count(now),
            policy.is_cooling(now)
        ),
        (Decision::None, 0, 0, false)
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
fn policy_totality() {
    // Arrange — every small combination of threshold, failures, cooldown and
    // recent reboots.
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
    let counts = [
        Decision::None,
        Decision::Reboot,
        Decision::SkipCooldown,
        Decision::SkipCap,
    ]
    .map(|decision| {
        decisions
            .iter()
            .filter(|observed| **observed == decision)
            .count()
    });

    // Assert — every case yields exactly one of the four decisions, and each
    // decision occurs at least once.
    assert_eq!((decisions.len(), counts.iter().sum::<usize>()), (96, 96));
    assert!(counts.iter().all(|count| *count > 0));
}

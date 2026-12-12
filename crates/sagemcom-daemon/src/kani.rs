// SPDX-License-Identifier: MIT

//! Kani harnesses for the pure configuration validation.
//!
//! The scheduled verification lane runs these harnesses on the dated nightly,
//! and a normal build does not compile this module (`DESIGN.md` §15.2). The
//! base configuration is valid and needs no filesystem lookup: `interface` is
//! `"auto"` and the socket path has an empty parent.

use std::path::PathBuf;
use std::time::Duration;

use crate::config::{ControlSection, DaemonConfig, DaemonSection, ModemSection, ProbesSection};
use crate::policy::{Decision, PolicyConfig, cap_count, decide_secs, recent_secs};

/// Set the interface that skips the system lookup.
const AUTO_INTERFACE: &str = "auto";
/// Set a non-empty modem host.
const HOST: &str = "192.168.1.1";
/// Set a non-empty modem user.
const USER: &str = "admin";
/// Set one absolute site URL.
const SITE: &str = "https://example.com";
/// Set a socket path whose parent is empty, so validation reads no directory.
const SOCKET: &str = "daemon.sock";
/// Set the longest symbolic string the never-panics harness explores.
const STRING_BOUND: usize = 16;
/// Set the reboots that the policy harnesses can count.
const HARNESS_REBOOTS: usize = 3;
/// Set the reboot cap that the cap harness fills.
const HARNESS_CAP: u32 = 3;

/// Build one valid configuration with a single site.
fn base_config() -> DaemonConfig {
    DaemonConfig {
        daemon: DaemonSection {
            interval_secs: 60,
            api_min_interval_ms: 500,
            probe_timeout_secs: 5,
            failure_threshold: 5,
            reboot_cooldown_secs: 1800,
            stuck_modem_cooldown_secs: 21_600,
            max_reboots_per_run: 12,
            scheduled_reboot_secs: 0,
            scheduled_reboot_weekday: String::new(),
            scheduled_reboot_time: String::new(),
            interface: AUTO_INTERFACE.to_owned(),
        },
        modem: ModemSection {
            host: HOST.to_owned(),
            port: 80,
            user: USER.to_owned(),
        },
        probes: ProbesSection {
            sites: vec![SITE.to_owned()],
        },
        control: ControlSection {
            socket_path: PathBuf::from(SOCKET),
        },
    }
}

#[kani::proof]
fn config_validate_never_panics() {
    let host: String = kani::any_where(|value: &String| value.len() <= STRING_BOUND);
    let user: String = kani::any_where(|value: &String| value.len() <= STRING_BOUND);
    let site: String = kani::any_where(|value: &String| value.len() <= STRING_BOUND);
    let mut config = base_config();
    config.daemon.interval_secs = kani::any();
    config.daemon.api_min_interval_ms = kani::any();
    config.daemon.probe_timeout_secs = kani::any();
    config.daemon.failure_threshold = kani::any();
    config.daemon.reboot_cooldown_secs = kani::any();
    config.daemon.stuck_modem_cooldown_secs = kani::any();
    config.daemon.max_reboots_per_run = kani::any();
    config.daemon.scheduled_reboot_secs = kani::any();
    config.modem.host = host;
    config.modem.port = kani::any();
    config.modem.user = user;
    config.probes.sites = vec![site];
    let _outcome = config.validate();
}

#[kani::proof]
fn config_validate_rejects_non_positive_interval() {
    let value: i64 = kani::any();
    kani::assume(value <= 0);
    let mut config = base_config();
    config.daemon.interval_secs = value;
    kani::assert(
        config.validate().is_err(),
        "a non-positive interval is rejected",
    );
}

#[kani::proof]
fn config_validate_rejects_non_positive_timeout() {
    let value: i64 = kani::any();
    kani::assume(value <= 0);
    let mut config = base_config();
    config.daemon.probe_timeout_secs = value;
    kani::assert(
        config.validate().is_err(),
        "a non-positive timeout is rejected",
    );
}

#[kani::proof]
fn config_validate_rejects_non_positive_threshold() {
    let value: i64 = kani::any();
    kani::assume(value <= 0);
    let mut config = base_config();
    config.daemon.failure_threshold = value;
    kani::assert(
        config.validate().is_err(),
        "a non-positive threshold is rejected",
    );
}

#[kani::proof]
fn config_validate_rejects_port_zero() {
    let mut config = base_config();
    config.modem.port = 0;
    kani::assert(config.validate().is_err(), "port 0 is rejected");
}

#[kani::proof]
fn config_validate_rejects_port_above_max() {
    let mut config = base_config();
    config.modem.port = 65_536;
    kani::assert(config.validate().is_err(), "port 65536 is rejected");
}

#[kani::proof]
fn config_validate_accepts_base_config() {
    kani::assert(
        base_config().validate().is_ok(),
        "the base configuration is valid",
    );
}

#[kani::proof]
fn kani_policy_decide_total() {
    // Arrange — every whole-second request the policy can see.
    let now: u64 = kani::any();
    let failures: u32 = kani::any();
    let threshold: u32 = kani::any();
    let max_reboots: u32 = kani::any();
    let cooling: bool = kani::any();
    let cooldown_until: Option<u64> = cooling.then_some(kani::any());
    let reboot_secs: [u64; HARNESS_REBOOTS] = kani::any();
    let cfg = PolicyConfig {
        failure_threshold: threshold,
        cooldown: Duration::ZERO,
        max_reboots,
    };

    // Act
    let decision = decide_secs(now, failures, cooldown_until, &reboot_secs, &cfg);

    // Assert — the decision respects the cap, the cooldown and the threshold.
    let recent_reboots = recent_secs(now, &reboot_secs);
    kani::assert(
        recent_reboots < cap_count(&cfg) || decision != Decision::Reboot,
        "a reboot is never returned at the cap",
    );
    kani::assert(
        !cooldown_until.is_some_and(|until| now < until) || decision != Decision::Reboot,
        "a reboot is never returned while cooling",
    );
    kani::assert(
        decision != Decision::Reboot || failures >= threshold,
        "a reboot needs the failure threshold",
    );
}

#[kani::proof]
fn kani_policy_no_reboot_while_cooling_or_at_cap() {
    // Arrange — the threshold is met, then the cooldown or the cap applies.
    let now: u64 = kani::any();
    let until: u64 = kani::any();
    let failures: u32 = kani::any();
    let threshold: u32 = kani::any();
    kani::assume(failures >= threshold);
    let cfg = PolicyConfig {
        failure_threshold: threshold,
        cooldown: Duration::ZERO,
        max_reboots: HARNESS_CAP,
    };

    // Act — a cooling policy with no reboot in the window.
    kani::assume(now < until);
    let cooling = decide_secs(now, failures, Some(until), &[0; HARNESS_REBOOTS], &cfg);
    // Act — a policy at the cap with every reboot inside the window.
    let capped = decide_secs(now, failures, None, &[now; HARNESS_REBOOTS], &cfg);

    // Assert — neither state allows a reboot.
    kani::assert(cooling != Decision::Reboot, "no reboot while cooling");
    kani::assert(capped != Decision::Reboot, "no reboot at the cap");
}

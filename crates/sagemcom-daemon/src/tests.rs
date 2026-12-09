// SPDX-License-Identifier: MIT

//! Cross-module suite checks for the parity row tables.
//!
//! Every row of `PARITY.md` §6.1 and §6.2 names the test that proves it. The
//! tables below repeat each row and its test names, and the checks fail when a
//! named test is missing from the module sources, so a dropped row cannot pass
//! silently. The pattern mirrors the CLI leaf tables in
//! `crates/sagemcom-cli/src/commands/tests.rs`.

/// Set the config unit-test source, checked for every named §6.1 test.
const CONFIG_TESTS: &str = include_str!("config/tests.rs");
/// Set the daemon unit-test source, checked for the named §6.1 startup test.
const DAEMON_TESTS: &str = include_str!("daemon/tests.rs");
/// Set the daemon functional-test source, checked for the named §6.3 tests.
const DAEMON_INTEGRATION_TESTS: &str = include_str!("../tests/daemon/main.rs");
/// Set the policy unit-test source, checked for every named §6.3 test.
const POLICY_TESTS: &str = include_str!("policy/tests.rs");
/// Set the probe unit-test source, checked for every named §6.2 test.
const PROBES_TESTS: &str = include_str!("probes/tests.rs");
/// Set the ladder unit-test source, checked for every named §6.2 test.
const LADDER_TESTS: &str = include_str!("ladder/tests.rs");
/// Set the probe integration-test source, checked for the named §6.2 tests.
const PROBE_INTEGRATION_TESTS: &str = include_str!("../tests/probes/main.rs");

/// Hold one parity row and the tests that prove it.
struct ParityRow {
    /// Set the row area, such as `daemon.interval_secs`.
    area: &'static str,
    /// List the test functions that prove the row.
    tests: &'static [&'static str],
}

/// Set the 13 `PARITY.md` §6.1 rows.
const CONFIG_ROWS: [ParityRow; 13] = [
    ParityRow {
        area: "daemon.interval_secs",
        tests: &["test_config_interval_positive_rejects_zero"],
    },
    ParityRow {
        area: "daemon.probe_timeout_secs",
        tests: &["test_config_probe_timeout_positive_rejects_zero"],
    },
    ParityRow {
        area: "daemon.failure_threshold",
        tests: &["test_config_threshold_positive_rejects_zero"],
    },
    ParityRow {
        area: "daemon.reboot_cooldown_secs",
        tests: &["test_config_cooldown_nonnegative_rejects_negative"],
    },
    ParityRow {
        area: "daemon.max_reboots_per_day",
        tests: &["test_config_cap_positive_rejects_zero"],
    },
    ParityRow {
        area: "daemon.interface",
        tests: &["test_config_interface_auto_or_exists_accepts_auto"],
    },
    ParityRow {
        area: "modem.host",
        tests: &["test_config_host_required_rejects_empty"],
    },
    ParityRow {
        area: "modem.port",
        tests: &["test_config_port_range_rejects_zero"],
    },
    ParityRow {
        area: "modem.user",
        tests: &["test_config_user_nonempty_rejects_empty"],
    },
    ParityRow {
        area: "probes.sites",
        tests: &["test_config_sites_nonempty_rejects_empty"],
    },
    ParityRow {
        area: "control.socket_path",
        tests: &["test_config_socket_parent_rejects_world_accessible"],
    },
    ParityRow {
        area: "unknown keys",
        tests: &["test_config_unknown_key_rejected"],
    },
    ParityRow {
        area: "password",
        tests: &[
            "test_config_missing_secret_exits_three",
            "test_daemon_startup_missing_secret_exits_three",
        ],
    },
];

/// Set the five `PARITY.md` §6.2 rows.
const LADDER_ROWS: [ParityRow; 5] = [
    ParityRow {
        area: "link gate",
        tests: &[
            "test_ladder_link_down_skips",
            "test_link_up_loopback_returns_false",
        ],
    },
    ParityRow {
        area: "modem reachable",
        tests: &[
            "test_ladder_modem_down_short_circuit",
            "test_tcp_reachable_closed_port_returns_false",
        ],
    },
    ParityRow {
        area: "wan status",
        tests: &[
            "test_ladder_wan_down",
            "test_ladder_wan_unknown_with_sites_ok_is_success",
        ],
    },
    ParityRow {
        area: "sites",
        tests: &[
            "test_ladder_sites_all_fail",
            "test_sites_ok_all_fail_returns_false",
            "test_sites_ok_one_success_among_failures_returns_true",
        ],
    },
    ParityRow {
        area: "one failure per cycle",
        tests: &["test_ladder_one_failure_per_cycle"],
    },
];

/// Set the three promoted `PARITY.md` §6.3 rows.
const POLICY_ROWS: [ParityRow; 3] = [
    ParityRow {
        area: "threshold",
        tests: &["policy_threshold_reboot", "daemon_reboot_after_threshold"],
    },
    ParityRow {
        area: "cooldown",
        tests: &[
            "policy_cooldown_freeze",
            "test_policy_cooldown_not_extended",
            "test_policy_decide_returns_skipcooldown_at_threshold_while_cooling",
            "daemon_cooldown",
        ],
    },
    ParityRow {
        area: "rolling cap",
        tests: &[
            "policy_cap_refuses",
            "test_policy_cap_prunes_older_than_24h",
            "daemon_cap",
        ],
    },
];

/// Return whether `source` declares a function named `name`.
fn declares(source: &str, name: &str) -> bool {
    source.contains(&format!("fn {name}("))
}

/// Return the areas of the rows whose tests are not all declared.
fn rows_missing_tests(rows: &[ParityRow], sources: &[&str]) -> Vec<&'static str> {
    rows.iter()
        .filter(|row| {
            row.tests
                .iter()
                .any(|test| !sources.iter().any(|source| declares(source, test)))
        })
        .map(|row| row.area)
        .collect()
}

#[test]
fn test_parity_config_rows_have_named_tests() {
    // Arrange
    let sources = [CONFIG_TESTS, DAEMON_TESTS];

    // Act
    let missing = rows_missing_tests(&CONFIG_ROWS, &sources);

    // Assert
    assert_eq!(missing, Vec::<&str>::new());
}

#[test]
fn test_parity_ladder_rows_have_named_tests() {
    // Arrange
    let sources = [PROBES_TESTS, LADDER_TESTS, PROBE_INTEGRATION_TESTS];

    // Act
    let missing = rows_missing_tests(&LADDER_ROWS, &sources);

    // Assert
    assert_eq!(missing, Vec::<&str>::new());
}

#[test]
fn test_parity_policy_rows_have_named_tests() {
    // Arrange
    let sources = [POLICY_TESTS, DAEMON_TESTS, DAEMON_INTEGRATION_TESTS];

    // Act
    let missing = rows_missing_tests(&POLICY_ROWS, &sources);

    // Assert
    assert_eq!(missing, Vec::<&str>::new());
}

#[test]
fn test_parity_rows_each_name_a_test() {
    // Arrange
    let unnamed: Vec<&str> = CONFIG_ROWS
        .iter()
        .chain(LADDER_ROWS.iter())
        .chain(POLICY_ROWS.iter())
        .filter(|row| row.tests.is_empty())
        .map(|row| row.area)
        .collect();

    // Assert
    assert_eq!(unnamed, Vec::<&str>::new());
}

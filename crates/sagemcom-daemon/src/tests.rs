// SPDX-License-Identifier: MIT

//! Cross-module suite checks for the parity row tables.
//!
//! Every row of `PARITY.md` §6.1 and §6.2 names the test that proves it. The
//! tables below repeat each row and its test names, and the checks fail when a
//! named test is missing from the module sources, so a dropped row cannot pass
//! silently. The pattern mirrors the CLI leaf tables in
//! `crates/sagemcom-cli/src/commands/tests.rs`.

/// Set the daemon config-loader test source, checked for every named §6.1 test.
const CONFIG_TESTS: &str = include_str!("config/tests.rs");
/// Set the schema validation tests that the daemon now shares.
const VALIDATE_TESTS: &str = include_str!("../../sagemcom-config/src/validate/tests.rs");
/// Set the schema parse tests that the daemon now shares.
const LOAD_TESTS: &str = include_str!("../../sagemcom-config/src/load/tests.rs");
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
/// Set the control unit-test source, checked for every named §6.4 test.
const CONTROL_TESTS: &str = include_str!("control/tests.rs");
/// Set the state unit-test source, checked for every named §6.4 test.
const STATE_TESTS: &str = include_str!("state/tests.rs");
/// Set the control integration-test source, checked for the named §6.4 tests.
const CONTROL_INTEGRATION_TESTS: &str = include_str!("../tests/control/main.rs");

/// Hold one parity row and the tests that prove it.
struct ParityRow {
    /// Set the row area, such as `daemon.interval_secs`.
    area: &'static str,
    /// List the test functions that prove the row.
    tests: &'static [&'static str],
}

/// Set the 14 `PARITY.md` §6.1 rows.
const CONFIG_ROWS: [ParityRow; 14] = [
    ParityRow {
        area: "daemon.interval_secs",
        tests: &["test_validate_daemon_interval_below_min_is_rejected"],
    },
    ParityRow {
        area: "daemon.probe_timeout_secs",
        tests: &["test_validate_probe_timeout_zero_is_rejected"],
    },
    ParityRow {
        area: "daemon.failure_threshold",
        tests: &["test_validate_failure_threshold_zero_is_rejected"],
    },
    ParityRow {
        area: "daemon.reboot_cooldown_secs",
        tests: &["test_validate_reboot_cooldown_negative_is_rejected"],
    },
    ParityRow {
        area: "daemon.max_reboots_per_run",
        tests: &["test_validate_max_reboots_zero_is_rejected"],
    },
    ParityRow {
        area: "daemon.scheduled_reboot_secs",
        tests: &[
            "test_validate_scheduled_seconds_zero_is_accepted",
            "test_validate_scheduled_seconds_negative_is_rejected",
            "test_validate_scheduled_seconds_above_max_is_rejected",
            "test_validate_scheduled_seconds_max_is_accepted",
        ],
    },
    ParityRow {
        area: "daemon.interface",
        tests: &["test_validate_interface_auto_is_accepted"],
    },
    ParityRow {
        area: "modem.host",
        tests: &["test_validate_default_config_names_the_host_key"],
    },
    ParityRow {
        area: "modem.port",
        tests: &["test_validate_port_zero_is_rejected"],
    },
    ParityRow {
        area: "modem.user",
        tests: &["test_validate_empty_user_names_the_user_key"],
    },
    ParityRow {
        area: "probes.sites",
        tests: &["test_validate_probes_empty_list_is_rejected"],
    },
    ParityRow {
        area: "control.socket_path",
        tests: &["test_validate_control_group_writable_socket_parent_is_rejected"],
    },
    ParityRow {
        area: "unknown keys",
        tests: &["test_load_unknown_daemon_field_names_the_section_field"],
    },
    ParityRow {
        area: "password",
        tests: &["test_validate_empty_password_names_the_password_key"],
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

/// Set the four promoted `PARITY.md` §6.3 rows.
const POLICY_ROWS: [ParityRow; 4] = [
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
    ParityRow {
        area: "scheduled",
        tests: &[
            "test_policy_scheduled_bypasses_cooldown",
            "test_policy_scheduled_at_cap_refused",
            "test_policy_scheduled_records_reboot_and_starts_cooldown",
            "daemon_scheduled_reboot",
            "daemon_scheduled_reboot_cap",
        ],
    },
];

/// Set the eight `PARITY.md` §6.4 control-plane rows.
const CONTROL_ROWS: [ParityRow; 8] = [
    ParityRow {
        area: "uds lifecycle",
        tests: &[
            "control_socket_lifecycle",
            "test_control_stale_socket_is_unlinked",
            "test_control_parent_mode_rejects_group_access",
            "control_peer_mismatch_returns_forbidden",
        ],
    },
    ParityRow {
        area: "GET /v1/status",
        tests: &[
            "control_status",
            "test_status_body_has_every_field",
            "test_status_body_before_a_check_has_null_check_and_reboot",
        ],
    },
    ParityRow {
        area: "GET /v1/config",
        tests: &["control_config_get"],
    },
    ParityRow {
        area: "POST /v1/reload",
        tests: &[
            "control_reload",
            "control_reload_then_get_shows_value",
            "control_reload_rejected_keeps_the_running_config",
        ],
    },
    ParityRow {
        area: "POST /v1/check",
        tests: &[
            "control_check_busy",
            "control_check_success_snapshot",
            "control_check_manual_does_not_reboot",
            "control_check_next_cycle_reboots_after_manual_threshold",
            "control_check_modem_failure_502",
        ],
    },
    ParityRow {
        area: "POST /v1/reboot",
        tests: &[
            "control_reboot_requires_confirm",
            "control_reboot_cap",
            "control_reboot_one_call",
            "control_reboot_modem_failure_502",
        ],
    },
    ParityRow {
        area: "POST /v1/stop",
        tests: &["control_stop"],
    },
    ParityRow {
        area: "error envelope",
        tests: &["control_error_body", "test_error_body_escapes_non_ascii"],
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
    let sources = [CONFIG_TESTS, VALIDATE_TESTS, LOAD_TESTS, DAEMON_TESTS];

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
fn test_parity_control_rows_have_named_tests() {
    // Arrange
    let sources = [
        CONTROL_TESTS,
        STATE_TESTS,
        CONTROL_INTEGRATION_TESTS,
        CONFIG_TESTS,
    ];

    // Act
    let missing = rows_missing_tests(&CONTROL_ROWS, &sources);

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
        .chain(CONTROL_ROWS.iter())
        .filter(|row| row.tests.is_empty())
        .map(|row| row.area)
        .collect();

    // Assert
    assert_eq!(unnamed, Vec::<&str>::new());
}

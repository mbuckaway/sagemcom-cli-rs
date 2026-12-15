// SPDX-License-Identifier: MIT

//! Unit tests for dotted get, set and list.

use serde_json::{Value, json};

use super::{GetOptions, KeyError, get, get_with_options, list, set, set_partial};
use crate::schema::Config;
use crate::secret::HiddenString;

fn base_config() -> Config {
    let mut config = Config::default();
    config.modem.host = "modem.example".to_owned();
    config.modem.user = "ada".to_owned();
    config.modem.password = HiddenString::from("s3cret");
    config.daemon.scheduled_reboot_weekday = "mon".to_owned();
    config.daemon.scheduled_reboot_time = "03:00".to_owned();
    config.control.socket_path = "daemon.sock".to_owned();
    config
}

fn assert_set_get(key: &str, sample: &str, expected: Value) {
    let mut config = base_config();
    set(&mut config, key, sample).expect("the set succeeds");
    let value = get_with_options(
        &config,
        key,
        GetOptions {
            reveal_secrets: true,
        },
    );
    assert_eq!(value, Ok(expected));
}

#[test]
fn test_keys_set_then_get_modem_host() {
    assert_set_get("modem.host", "other.example", json!("other.example"));
}

#[test]
fn test_keys_set_then_get_modem_port() {
    assert_set_get("modem.port", "8081", json!(8081));
}

#[test]
fn test_keys_set_then_get_modem_user() {
    assert_set_get("modem.user", "bob", json!("bob"));
}

#[test]
fn test_keys_set_then_get_modem_password() {
    assert_set_get("modem.password", "n3wpass", json!("n3wpass"));
}

#[test]
fn test_keys_set_then_get_modem_protocol() {
    assert_set_get("modem.protocol", "rest", json!("rest"));
}

#[test]
fn test_keys_set_then_get_connection_timeout() {
    assert_set_get("connection.timeout_secs", "45.5", json!(45.5));
}

#[test]
fn test_keys_set_then_get_connection_min_interval() {
    assert_set_get("connection.min_request_interval_ms", "250", json!(250));
}

#[test]
fn test_keys_set_then_get_connection_ca_cert() {
    assert_set_get("connection.ca_cert", "/tmp/ca.pem", json!("/tmp/ca.pem"));
}

#[test]
fn test_keys_set_then_get_connection_verify_tls() {
    assert_set_get("connection.verify_tls", "false", json!(false));
}

#[test]
fn test_keys_set_then_get_connection_saltrouter_compat() {
    assert_set_get("connection.saltrouter_compat", "true", json!(true));
}

#[test]
fn test_keys_set_then_get_output_format() {
    assert_set_get("output.format", "pretty", json!("pretty"));
}

#[test]
fn test_keys_set_then_get_output_format_human() {
    assert_set_get("output.format", "human", json!("human"));
}

#[test]
fn test_keys_set_then_get_output_color() {
    assert_set_get("output.color", "never", json!("never"));
}

#[test]
fn test_keys_set_then_get_output_colors_heading() {
    assert_set_get("output.colors.heading", "red", json!("red"));
}

#[test]
fn test_keys_set_then_get_output_colors_key() {
    assert_set_get("output.colors.key", "green", json!("green"));
}

#[test]
fn test_keys_set_then_get_output_colors_string() {
    assert_set_get("output.colors.string", "default", json!("default"));
}

#[test]
fn test_keys_set_then_get_output_colors_number() {
    assert_set_get("output.colors.number", "yellow", json!("yellow"));
}

#[test]
fn test_keys_set_then_get_output_colors_boolean_true() {
    assert_set_get(
        "output.colors.boolean_true",
        "brightgreen",
        json!("brightgreen"),
    );
}

#[test]
fn test_keys_set_then_get_output_colors_boolean_false() {
    assert_set_get(
        "output.colors.boolean_false",
        "brightred",
        json!("brightred"),
    );
}

#[test]
fn test_keys_set_then_get_output_colors_null() {
    assert_set_get("output.colors.null", "grey", json!("grey"));
}

#[test]
fn test_keys_set_then_get_output_colors_info() {
    assert_set_get("output.colors.info", "brightcyan", json!("brightcyan"));
}

#[test]
fn test_keys_set_then_get_output_colors_ok() {
    assert_set_get("output.colors.ok", "green", json!("green"));
}

#[test]
fn test_keys_set_then_get_output_colors_warn() {
    assert_set_get("output.colors.warn", "brightyellow", json!("brightyellow"));
}

#[test]
fn test_keys_set_then_get_output_colors_error() {
    assert_set_get("output.colors.error", "red", json!("red"));
}

#[test]
fn test_keys_set_then_get_output_colors_muted() {
    assert_set_get("output.colors.muted", "brightblack", json!("brightblack"));
}

#[test]
fn test_keys_set_then_get_daemon_interval() {
    assert_set_get("daemon.interval_secs", "120", json!(120));
}

#[test]
fn test_keys_set_then_get_daemon_probe_timeout() {
    assert_set_get("daemon.probe_timeout_secs", "7", json!(7));
}

#[test]
fn test_keys_set_then_get_daemon_failure_threshold() {
    assert_set_get("daemon.failure_threshold", "9", json!(9));
}

#[test]
fn test_keys_set_then_get_daemon_reboot_cooldown() {
    assert_set_get("daemon.reboot_cooldown_secs", "0", json!(0));
}

#[test]
fn test_keys_set_then_get_daemon_max_reboots() {
    assert_set_get("daemon.max_reboots_per_run", "3", json!(3));
}

#[test]
fn test_keys_set_then_get_daemon_stuck_cooldown() {
    assert_set_get("daemon.stuck_modem_cooldown_secs", "600", json!(600));
}

#[test]
fn test_keys_set_then_get_daemon_scheduled_seconds() {
    assert_set_get("daemon.scheduled_reboot_secs", "0", json!(0));
}

#[test]
fn test_keys_set_then_get_daemon_weekday() {
    assert_set_get("daemon.scheduled_reboot_weekday", "tue", json!("tue"));
}

#[test]
fn test_keys_set_then_get_daemon_time() {
    assert_set_get("daemon.scheduled_reboot_time", "04:30", json!("04:30"));
}

#[test]
fn test_keys_set_then_get_daemon_timezone() {
    assert_set_get("daemon.schedule_timezone", "UTC", json!("UTC"));
}

#[test]
fn test_keys_set_then_get_daemon_interface() {
    assert_set_get("daemon.interface", "auto", json!("auto"));
}

#[test]
fn test_keys_set_then_get_daemon_require_grant() {
    assert_set_get("daemon.require_local_network_grant", "false", json!(false));
}

#[test]
fn test_keys_set_then_get_probes_sites() {
    assert_set_get(
        "probes.sites",
        "https://a.example, https://b.example",
        json!(["https://a.example", "https://b.example"]),
    );
}

#[test]
fn test_keys_set_then_get_control_socket_path() {
    assert_set_get("control.socket_path", "other.sock", json!("other.sock"));
}

#[test]
fn test_keys_set_then_get_logging_file() {
    assert_set_get(
        "logging.file",
        "/var/log/sagemcom.log",
        json!("/var/log/sagemcom.log"),
    );
}

#[test]
fn test_keys_set_then_get_logging_filter() {
    assert_set_get("logging.filter", "debug", json!("debug"));
}

#[test]
fn test_keys_set_then_get_logging_max_bytes() {
    assert_set_get("logging.max_bytes", "2048", json!(2048));
}

#[test]
fn test_keys_set_then_get_logging_max_files() {
    assert_set_get("logging.max_files", "3", json!(3));
}

#[test]
fn test_keys_get_unknown_field_returns_unknown() {
    // Arrange
    let config = base_config();

    // Act
    let result = get(&config, "daemon.nope");

    // Assert
    assert_eq!(
        result,
        Err(KeyError::Unknown {
            key: "daemon.nope".to_owned(),
        })
    );
}

#[test]
fn test_keys_get_unknown_section_returns_unknown() {
    // Arrange
    let config = base_config();

    // Act
    let result = get(&config, "nope.host");

    // Assert
    assert_eq!(
        result,
        Err(KeyError::Unknown {
            key: "nope.host".to_owned(),
        })
    );
}

#[test]
fn test_keys_get_key_without_field_returns_unknown() {
    // Arrange
    let config = base_config();

    // Act
    let result = get(&config, "daemon");

    // Assert
    assert_eq!(
        result,
        Err(KeyError::Unknown {
            key: "daemon".to_owned(),
        })
    );
}

#[test]
fn test_keys_get_key_with_extra_part_returns_unknown() {
    // Arrange
    let config = base_config();

    // Act
    let result = get(&config, "daemon.interval_secs.extra");

    // Assert
    assert_eq!(
        result,
        Err(KeyError::Unknown {
            key: "daemon.interval_secs.extra".to_owned(),
        })
    );
}

#[test]
fn test_keys_get_empty_key_returns_unknown() {
    // Arrange
    let config = base_config();

    // Act
    let result = get(&config, "");

    // Assert
    assert_eq!(result, Err(KeyError::Unknown { key: String::new() }));
}

#[test]
fn test_keys_get_schema_version_returns_unknown() {
    // Arrange
    let config = base_config();

    // Act
    let result = get(&config, "schema_version");

    // Assert
    assert_eq!(
        result,
        Err(KeyError::Unknown {
            key: "schema_version".to_owned(),
        })
    );
}

#[test]
fn test_keys_set_unknown_key_returns_unknown() {
    // Arrange
    let mut config = base_config();

    // Act
    let result = set(&mut config, "daemon.nope", "1");

    // Assert
    assert_eq!(
        result,
        Err(KeyError::Unknown {
            key: "daemon.nope".to_owned(),
        })
    );
}

#[test]
fn test_keys_set_wrong_type_returns_invalid() {
    // Arrange
    let mut config = base_config();

    // Act
    let result = set(&mut config, "daemon.interval_secs", "abc");

    // Assert
    assert!(matches!(
        result,
        Err(KeyError::Invalid { key, .. }) if key == "daemon.interval_secs"
    ));
}

#[test]
fn test_keys_set_float_wrong_type_returns_invalid() {
    // Arrange
    let mut config = base_config();

    // Act
    let result = set(&mut config, "connection.timeout_secs", "abc");

    // Assert
    assert!(matches!(
        result,
        Err(KeyError::Invalid { key, .. }) if key == "connection.timeout_secs"
    ));
}

#[test]
fn test_keys_set_bool_wrong_type_returns_invalid() {
    // Arrange
    let mut config = base_config();

    // Act
    let result = set(&mut config, "connection.verify_tls", "yes");

    // Assert
    assert!(matches!(
        result,
        Err(KeyError::Invalid { key, .. }) if key == "connection.verify_tls"
    ));
}

#[test]
fn test_keys_set_enum_wrong_value_returns_invalid() {
    // Arrange
    let mut config = base_config();

    // Act
    let result = set(&mut config, "output.format", "xml");

    // Assert
    assert!(matches!(
        result,
        Err(KeyError::Invalid { key, .. }) if key == "output.format"
    ));
}

#[test]
fn test_keys_set_output_color_invalid_value_returns_invalid() {
    // Arrange
    let mut config = base_config();
    let before = config.clone();

    // Act
    let result = set(&mut config, "output.color", "sometimes");

    // Assert
    assert!(matches!(
        result,
        Err(KeyError::Invalid { key, .. }) if key == "output.color"
    ));
    assert_eq!(config, before);
}

#[test]
fn test_keys_set_output_colors_item_invalid_value_returns_invalid() {
    // Arrange
    let mut config = base_config();
    let before = config.clone();

    // Act
    let result = set(&mut config, "output.colors.heading", "chartreuse");

    // Assert
    assert!(matches!(
        result,
        Err(KeyError::Invalid { key, .. }) if key == "output.colors.heading"
    ));
    assert_eq!(config, before);
}

#[test]
fn test_keys_get_unknown_output_colors_item_returns_unknown() {
    // Arrange
    let config = base_config();

    // Act
    let result = get(&config, "output.colors.bogus");

    // Assert
    assert_eq!(
        result,
        Err(KeyError::Unknown {
            key: "output.colors.bogus".to_owned(),
        })
    );
}

#[test]
fn test_keys_set_unknown_output_colors_item_returns_unknown() {
    // Arrange
    let mut config = base_config();

    // Act
    let result = set(&mut config, "output.colors.bogus", "red");

    // Assert
    assert_eq!(
        result,
        Err(KeyError::Unknown {
            key: "output.colors.bogus".to_owned(),
        })
    );
}

#[test]
fn test_keys_set_probes_sites_rejects_empty_item() {
    // Arrange
    let mut config = base_config();
    let before = config.clone();

    // Act
    let result = set(&mut config, "probes.sites", "https://a.example,,");

    // Assert
    assert!(matches!(
        result,
        Err(KeyError::Invalid { key, .. }) if key == "probes.sites"
    ));
    assert_eq!(config, before);
}

#[test]
fn test_keys_set_invalid_range_does_not_mutate() {
    // Arrange
    let mut config = base_config();
    let before = config.clone();

    // Act
    let result = set(&mut config, "daemon.interval_secs", "0");

    // Assert
    assert!(matches!(
        result,
        Err(KeyError::Invalid { key, .. }) if key == "daemon.interval_secs"
    ));
    assert_eq!(config, before);
}

#[test]
fn test_keys_set_required_empty_does_not_mutate() {
    // Arrange
    let mut config = base_config();
    let before = config.clone();

    // Act
    let result = set(&mut config, "modem.host", "");

    // Assert
    assert!(matches!(
        result,
        Err(KeyError::Invalid { key, .. }) if key == "modem.host"
    ));
    assert_eq!(config, before);
}

#[test]
fn test_keys_get_password_redacts_by_default() {
    // Arrange
    let config = base_config();

    // Act
    let result = get(&config, "modem.password");

    // Assert
    assert_eq!(result, Ok(json!("***")));
}

#[test]
fn test_keys_get_password_reveals_when_asked() {
    // Arrange
    let config = base_config();

    // Act
    let result = get_with_options(
        &config,
        "modem.password",
        GetOptions {
            reveal_secrets: true,
        },
    );

    // Assert
    assert_eq!(result, Ok(json!("s3cret")));
}

#[test]
fn test_keys_get_non_secret_is_not_redacted() {
    // Arrange
    let config = base_config();

    // Act
    let result = get(&config, "modem.host");

    // Assert
    assert_eq!(result, Ok(json!("modem.example")));
}

#[test]
fn test_keys_list_redacts_the_password() {
    // Arrange
    let config = base_config();

    // Act
    let value = list(&config)
        .into_iter()
        .find(|(key, _value)| key == "modem.password")
        .map(|(_key, value)| value);

    // Assert
    assert_eq!(value, Some(json!("***")));
}

#[test]
fn test_keys_list_returns_every_leaf() {
    // Arrange
    let config = base_config();

    // Act
    let leaves = list(&config);

    // Assert
    assert_eq!(leaves.len(), 42);
}

#[test]
fn test_keys_list_flattens_output_colors_in_field_order() {
    // Arrange
    let config = base_config();
    let leaves = list(&config);

    // Act
    let color_keys: Vec<&str> = leaves
        .iter()
        .filter(|(key, _value)| key.starts_with("output.colors."))
        .map(|(key, _value)| key.as_str())
        .collect();

    // Assert
    assert_eq!(
        color_keys,
        [
            "output.colors.heading",
            "output.colors.key",
            "output.colors.string",
            "output.colors.number",
            "output.colors.boolean_true",
            "output.colors.boolean_false",
            "output.colors.null",
            "output.colors.info",
            "output.colors.ok",
            "output.colors.warn",
            "output.colors.error",
            "output.colors.muted",
        ]
    );
}

#[test]
fn test_keys_list_contains_output_color_and_colors_defaults() {
    // Arrange
    let config = base_config();
    let leaves = list(&config);

    // Act
    let color = leaves
        .iter()
        .find(|(key, _value)| key == "output.color")
        .map(|(_key, value)| value.clone());
    let heading = leaves
        .iter()
        .find(|(key, _value)| key == "output.colors.heading")
        .map(|(_key, value)| value.clone());

    // Assert
    assert_eq!(color, Some(json!("auto")));
    assert_eq!(heading, Some(json!("brightcyan")));
}

#[test]
fn test_keys_list_omits_the_schema_version() {
    // Arrange
    let config = base_config();

    // Act
    let leaves = list(&config);

    // Assert
    assert!(leaves.iter().all(|(key, _value)| key != "schema_version"));
}

#[test]
fn test_keys_list_contains_the_password_key() {
    // Arrange
    let config = base_config();

    // Act
    let leaves = list(&config);

    // Assert
    assert!(leaves.iter().any(|(key, _value)| key == "modem.password"));
}

#[test]
fn test_keys_set_float_non_finite_returns_invalid() {
    // Arrange
    let mut config = base_config();

    // Act
    let result = set(&mut config, "connection.timeout_secs", "NaN");

    // Assert
    assert!(matches!(
        result,
        Err(KeyError::Invalid { key, .. }) if key == "connection.timeout_secs"
    ));
}

#[test]
fn test_keys_set_partial_sets_the_host_while_the_user_is_empty() {
    // Arrange
    let mut config = Config::default();

    // Act
    let result = set_partial(&mut config, "modem.host", "modem.example");

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(config.modem.host, "modem.example");
}

#[test]
fn test_keys_set_partial_sets_the_user_while_the_host_is_empty() {
    // Arrange
    let mut config = Config::default();

    // Act
    let result = set_partial(&mut config, "modem.user", "ada");

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(config.modem.user, "ada");
}

#[test]
fn test_keys_set_partial_sets_the_password_while_the_host_is_empty() {
    // Arrange
    let mut config = Config::default();

    // Act
    let result = set_partial(&mut config, "modem.password", "s3cret");

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(config.modem.password.expose(), "s3cret");
}

#[test]
fn test_keys_set_partial_rejects_an_empty_required_target() {
    // Arrange
    let mut config = base_config();

    // Act
    let result = set_partial(&mut config, "modem.user", "");

    // Assert
    assert!(matches!(result, Err(KeyError::Invalid { .. })));
    assert_eq!(config.modem.user, "ada");
}

#[test]
fn test_keys_set_partial_still_validates_an_unrelated_range() {
    // Arrange
    let mut config = Config::default();

    // Act
    let result = set_partial(&mut config, "daemon.interval_secs", "0");

    // Assert
    assert!(result.is_err_and(|error| error.to_string().contains("1..=86400")));
}

#[test]
fn test_keys_set_partial_accepts_a_valid_value_while_another_key_is_empty() {
    // Arrange
    let mut config = Config::default();

    // Act
    let result = set_partial(&mut config, "daemon.interval_secs", "30");

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(config.daemon.interval_secs, 30);
}

#[test]
fn test_keys_set_partial_unknown_key_is_unknown() {
    // Arrange
    let mut config = Config::default();

    // Act
    let result = set_partial(&mut config, "nope.host", "x");

    // Assert
    assert!(matches!(result, Err(KeyError::Unknown { .. })));
}

#[test]
fn test_keys_set_still_rejects_an_incomplete_document() {
    // Arrange
    let mut config = Config::default();

    // Act
    let result = set(&mut config, "modem.host", "modem.example");

    // Assert
    assert!(matches!(result, Err(KeyError::Invalid { .. })));
    assert_eq!(config.modem.host, "");
}

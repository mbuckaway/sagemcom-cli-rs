// SPDX-License-Identifier: MIT

//! Unit tests for configuration validation.

use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;

use tempfile::TempDir;

use super::{ValidationError, validate};
use crate::schema::{ColorMode, ColorName, Config};
use crate::secret::HiddenString;

fn valid_config() -> Config {
    let mut config = Config::default();
    config.modem.host = "modem.example".to_owned();
    config.modem.user = "ada".to_owned();
    config.modem.password = HiddenString::from("s3cret");
    config.control.socket_path = "daemon.sock".to_owned();
    config
}

fn site_of_length(length: usize) -> String {
    let prefix = "https://example.com/";
    format!("{prefix}{}", "a".repeat(length - prefix.len()))
}

fn loopback_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "lo0",
        _ => "lo",
    }
}

#[test]
fn test_validate_valid_config_is_accepted() {
    // Arrange
    let config = valid_config();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_custom_output_colors_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.output.color = ColorMode::Never;
    config.output.colors.heading = ColorName::Red;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_default_config_names_the_host_key() {
    // Arrange
    let config = Config::default();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Err(ValidationError::Required { key: "modem.host" }));
}

#[test]
fn test_validate_empty_user_names_the_user_key() {
    // Arrange
    let mut config = valid_config();
    config.modem.user = String::new();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Err(ValidationError::Required { key: "modem.user" }));
}

#[test]
fn test_validate_empty_password_names_the_password_key() {
    // Arrange
    let mut config = valid_config();
    config.modem.password = HiddenString::from("");

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Required {
            key: "modem.password",
        })
    );
}

#[test]
fn test_validate_port_zero_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.modem.port = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "modem.port",
            rule: "1..=65535",
            value: "0".to_owned(),
        })
    );
}

#[test]
fn test_validate_port_one_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.modem.port = 1;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_port_max_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.modem.port = 65_535;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_timeout_zero_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.connection.timeout_secs = 0.0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Timeout {
            key: "connection.timeout_secs",
            value: "0".to_owned(),
        })
    );
}

#[test]
fn test_validate_timeout_negative_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.connection.timeout_secs = -1.0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Timeout {
            key: "connection.timeout_secs",
            value: "-1".to_owned(),
        })
    );
}

#[test]
fn test_validate_timeout_nan_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.connection.timeout_secs = f64::NAN;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Timeout {
            key: "connection.timeout_secs",
            value: "NaN".to_owned(),
        })
    );
}

#[test]
fn test_validate_timeout_infinite_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.connection.timeout_secs = f64::INFINITY;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Timeout {
            key: "connection.timeout_secs",
            value: "inf".to_owned(),
        })
    );
}

#[test]
fn test_validate_timeout_smallest_positive_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.connection.timeout_secs = f64::MIN_POSITIVE;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_timeout_largest_finite_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.connection.timeout_secs = f64::MAX;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_min_interval_zero_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.connection.min_request_interval_ms = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_min_interval_max_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.connection.min_request_interval_ms = 86_400_000;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_min_interval_above_max_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.connection.min_request_interval_ms = 86_400_001;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "connection.min_request_interval_ms",
            rule: "0..=86400000",
            value: "86400001".to_owned(),
        })
    );
}

#[test]
fn test_validate_daemon_interval_below_min_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.interval_secs = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "daemon.interval_secs",
            rule: "1..=86400",
            value: "0".to_owned(),
        })
    );
}

#[test]
fn test_validate_daemon_interval_min_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.interval_secs = 1;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_daemon_interval_max_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.interval_secs = 86_400;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_daemon_interval_above_max_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.interval_secs = 86_401;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "daemon.interval_secs",
            rule: "1..=86400",
            value: "86401".to_owned(),
        })
    );
}

#[test]
fn test_validate_probe_timeout_zero_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.probe_timeout_secs = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "daemon.probe_timeout_secs",
            rule: "> 0",
            value: "0".to_owned(),
        })
    );
}

#[test]
fn test_validate_probe_timeout_one_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.probe_timeout_secs = 1;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_failure_threshold_zero_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.failure_threshold = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "daemon.failure_threshold",
            rule: "> 0",
            value: "0".to_owned(),
        })
    );
}

#[test]
fn test_validate_failure_threshold_one_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.failure_threshold = 1;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_reboot_cooldown_negative_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.reboot_cooldown_secs = -1;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "daemon.reboot_cooldown_secs",
            rule: ">= 0",
            value: "-1".to_owned(),
        })
    );
}

#[test]
fn test_validate_reboot_cooldown_zero_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.reboot_cooldown_secs = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_reboot_cooldown_largest_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.reboot_cooldown_secs = i64::MAX;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_max_reboots_zero_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.max_reboots_per_run = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "daemon.max_reboots_per_run",
            rule: "> 0",
            value: "0".to_owned(),
        })
    );
}

#[test]
fn test_validate_max_reboots_one_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.max_reboots_per_run = 1;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_stuck_cooldown_negative_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.stuck_modem_cooldown_secs = -1;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "daemon.stuck_modem_cooldown_secs",
            rule: "0..=2592000",
            value: "-1".to_owned(),
        })
    );
}

#[test]
fn test_validate_stuck_cooldown_zero_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.stuck_modem_cooldown_secs = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_stuck_cooldown_max_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.stuck_modem_cooldown_secs = 2_592_000;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_stuck_cooldown_above_max_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.stuck_modem_cooldown_secs = 2_592_001;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "daemon.stuck_modem_cooldown_secs",
            rule: "0..=2592000",
            value: "2592001".to_owned(),
        })
    );
}

#[test]
fn test_validate_scheduled_seconds_negative_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.scheduled_reboot_secs = -1;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "daemon.scheduled_reboot_secs",
            rule: "0..=2592000",
            value: "-1".to_owned(),
        })
    );
}

#[test]
fn test_validate_scheduled_seconds_zero_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.scheduled_reboot_secs = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_scheduled_seconds_max_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.scheduled_reboot_secs = 2_592_000;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_scheduled_seconds_above_max_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.scheduled_reboot_secs = 2_592_001;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "daemon.scheduled_reboot_secs",
            rule: "0..=2592000",
            value: "2592001".to_owned(),
        })
    );
}

#[test]
fn test_validate_weekday_without_time_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.scheduled_reboot_weekday = "mon".to_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::WeeklyPairIncomplete {
            key: "daemon.scheduled_reboot_weekday",
            other: "daemon.scheduled_reboot_time",
        })
    );
}

#[test]
fn test_validate_time_without_weekday_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.scheduled_reboot_time = "03:00".to_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::WeeklyPairIncomplete {
            key: "daemon.scheduled_reboot_time",
            other: "daemon.scheduled_reboot_weekday",
        })
    );
}

#[test]
fn test_validate_weekly_pair_with_zero_interval_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.scheduled_reboot_weekday = "mon".to_owned();
    config.daemon.scheduled_reboot_time = "03:00".to_owned();
    config.daemon.scheduled_reboot_secs = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_weekly_pair_with_interval_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.scheduled_reboot_weekday = "mon".to_owned();
    config.daemon.scheduled_reboot_time = "03:00".to_owned();
    config.daemon.scheduled_reboot_secs = 3600;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::WeeklyPairConflict {
            key: "daemon.scheduled_reboot_weekday",
        })
    );
}

#[test]
fn test_validate_timezone_system_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.schedule_timezone = "system".to_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_timezone_known_zone_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.schedule_timezone = "UTC".to_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_timezone_unknown_zone_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.schedule_timezone = "Not/AZone".to_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Timezone {
            key: "daemon.schedule_timezone",
            value: "Not/AZone".to_owned(),
        })
    );
}

#[test]
fn test_validate_interface_auto_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.interface = "auto".to_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_interface_loopback_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.daemon.interface = loopback_name().to_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_interface_unknown_name_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.daemon.interface = "sagemcom-missing-interface".to_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Interface {
            key: "daemon.interface",
            value: "sagemcom-missing-interface".to_owned(),
        })
    );
}

#[test]
fn test_validate_probes_empty_list_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = Vec::new();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::SiteCount {
            key: "probes.sites",
            count: 0,
        })
    );
}

#[test]
fn test_validate_probes_one_site_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = vec!["https://example.com".to_owned()];

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_probes_sixteen_sites_are_accepted() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = (0..16)
        .map(|index| format!("https://example.com/{index}"))
        .collect();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_probes_seventeen_sites_are_rejected() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = (0..17)
        .map(|index| format!("https://example.com/{index}"))
        .collect();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::SiteCount {
            key: "probes.sites",
            count: 17,
        })
    );
}

#[test]
fn test_validate_probes_site_of_2048_characters_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = vec![site_of_length(2048)];

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_probes_site_of_2049_characters_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = vec![site_of_length(2049)];

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::SiteTooLong {
            key: "probes.sites",
            index: 0,
            length: 2049,
        })
    );
}

#[test]
fn test_validate_probes_site_without_scheme_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = vec!["example.com".to_owned()];

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::SiteUrl {
            key: "probes.sites",
            index: 0,
            value: "example.com".to_owned(),
        })
    );
}

#[test]
fn test_validate_probes_ftp_url_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = vec!["ftp://example.com".to_owned()];

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::SiteUrl {
            key: "probes.sites",
            index: 0,
            value: "ftp://example.com".to_owned(),
        })
    );
}

#[test]
fn test_validate_probes_url_without_host_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = vec!["https://".to_owned()];

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::SiteUrl {
            key: "probes.sites",
            index: 0,
            value: "https://".to_owned(),
        })
    );
}

#[test]
fn test_validate_probes_http_url_with_port_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = vec!["http://example.com:8080/health".to_owned()];

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_probes_url_with_user_info_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = vec!["https://user@example.com/health".to_owned()];

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_probes_ipv6_url_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = vec!["https://[::1]:8080/health".to_owned()];

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_logging_filter_empty_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.logging.filter = String::new();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Required {
            key: "logging.filter",
        })
    );
}

#[test]
fn test_validate_logging_max_bytes_zero_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.logging.max_bytes = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "logging.max_bytes",
            rule: "> 0",
            value: "0".to_owned(),
        })
    );
}

#[test]
fn test_validate_logging_max_bytes_one_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.logging.max_bytes = 1;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_logging_max_files_zero_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.logging.max_files = 0;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "logging.max_files",
            rule: "1..=100",
            value: "0".to_owned(),
        })
    );
}

#[test]
fn test_validate_logging_max_files_one_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.logging.max_files = 1;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_logging_max_files_max_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.logging.max_files = 100;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_logging_max_files_above_max_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.logging.max_files = 101;

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::Range {
            key: "logging.max_files",
            rule: "1..=100",
            value: "101".to_owned(),
        })
    );
}

#[test]
fn test_validate_control_private_socket_parent_is_accepted() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
    let mut config = valid_config();
    config.control.socket_path = dir
        .path()
        .join("daemon.sock")
        .to_string_lossy()
        .into_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_validate_control_group_writable_socket_parent_is_rejected() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o775))?;
    let mut config = valid_config();
    config.control.socket_path = dir
        .path()
        .join("daemon.sock")
        .to_string_lossy()
        .into_owned();

    // Act
    let result = validate(&config);
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::SocketParentMode {
            path: dir.path().to_path_buf(),
            mode: 0o775,
        })
    );
    Ok(())
}

#[test]
fn test_validate_control_read_only_group_socket_parent_is_accepted() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755))?;
    let mut config = valid_config();
    config.control.socket_path = dir
        .path()
        .join("daemon.sock")
        .to_string_lossy()
        .into_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_validate_control_missing_socket_parent_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.control.socket_path = "/sagemcom-nonexistent-parent/daemon.sock".to_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_control_unreadable_socket_parent_is_rejected() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let blocked = dir.path().join("blocked");
    fs::create_dir(&blocked)?;
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000))?;
    let mut config = valid_config();
    config.control.socket_path = blocked
        .join("child/daemon.sock")
        .to_string_lossy()
        .into_owned();

    // Act
    let result = validate(&config);
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o700))?;

    // Assert
    assert!(matches!(
        result,
        Err(ValidationError::SocketParentRead { .. })
    ));
    Ok(())
}

#[test]
fn test_validate_control_default_socket_path_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.control.socket_path = String::new();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_control_relative_socket_name_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.control.socket_path = "daemon.sock".to_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_control_root_socket_path_is_accepted() {
    // Arrange
    let mut config = valid_config();
    config.control.socket_path = "/".to_owned();

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_validate_probes_unterminated_ipv6_url_is_rejected() {
    // Arrange
    let mut config = valid_config();
    config.probes.sites = vec!["https://[::1".to_owned()];

    // Act
    let result = validate(&config);

    // Assert
    assert_eq!(
        result,
        Err(ValidationError::SiteUrl {
            key: "probes.sites",
            index: 0,
            value: "https://[::1".to_owned(),
        })
    );
}

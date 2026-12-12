// SPDX-License-Identifier: MIT

use std::error::Error;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use secrecy::ExposeSecret;

use super::{
    ConfigError, ConfigPatch, ControlPatch, DEFAULT_API_MIN_INTERVAL_MS,
    DEFAULT_SCHEDULED_REBOOT_SECS, DaemonConfig, InitError, LoadedConfig, MAX_API_MIN_INTERVAL_MS,
    MAX_SCHEDULED_REBOOT_SECS, MAX_STUCK_COOLDOWN_SECS, Platform, STUCK_COOLDOWN_DEFAULT_SECS,
    SecretError, changed_fields, default_config_path, default_env_file, default_socket_path,
    init_config, load_config, load_secret, parse_patch, persist, resolve_config_path, template,
    update_from_patch,
};
use serde_json::json;
use tempfile::TempDir;

/// Return no environment value.
fn no_env(_key: &str) -> Option<String> {
    None
}

/// Build the expected field error.
fn invalid(field: &'static str, message: &str) -> ConfigError {
    ConfigError::Invalid {
        field,
        message: message.to_owned(),
    }
}

/// Write one env file and give it the 0600 mode that the loader requires.
fn write_private_env(path: &Path, body: &str) -> Result<(), Box<dyn Error>> {
    fs::write(path, body)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

/// Create a private directory under `dir` for the control socket.
fn private_dir(dir: &Path) -> PathBuf {
    let path = dir.join("private");
    fs::create_dir(&path).expect("create the private directory");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
        .expect("set the private directory mode");
    path
}

/// Build a config that passes every validation rule.
fn valid_config(dir: &Path) -> DaemonConfig {
    let mut config = DaemonConfig::default();
    config.modem.host = "192.168.1.1".to_owned();
    config.control.socket_path = private_dir(dir).join("daemon.sock");
    config
}

/// Build a valid config with the weekly weekday and time set.
fn weekly_config(dir: &Path, weekday: &str, time: &str) -> DaemonConfig {
    let mut config = valid_config(dir);
    config.daemon.scheduled_reboot_weekday = weekday.to_owned();
    config.daemon.scheduled_reboot_time = time.to_owned();
    config
}

#[test]
fn test_config_defaults_match_the_table() {
    // Arrange
    let config = DaemonConfig::default();

    // Act
    let values = (
        config.daemon.interval_secs,
        config.daemon.probe_timeout_secs,
        config.daemon.failure_threshold,
        config.daemon.reboot_cooldown_secs,
        config.daemon.max_reboots_per_run,
        config.daemon.scheduled_reboot_secs,
    );
    let text = (
        config.daemon.scheduled_reboot_weekday.as_str(),
        config.daemon.scheduled_reboot_time.as_str(),
        config.daemon.interface.as_str(),
        config.modem.host.as_str(),
        config.modem.port,
        config.modem.user.as_str(),
        config.probes.sites.clone(),
    );

    // Assert
    assert_eq!(values, (60, 5, 5, 1800, 12, 0));
    assert_eq!(
        text,
        (
            "",
            "",
            "auto",
            "",
            80,
            "admin",
            vec![
                "https://www.google.com/generate_204".to_owned(),
                "https://cloudflare.com/cdn-cgi/trace".to_owned(),
                "https://example.com".to_owned(),
            ],
        )
    );
}

#[test]
fn test_config_validate_accepts_valid_config() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let config = valid_config(dir.path());

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_validate_reports_the_daemon_section_first() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.interval_secs = 0;
    config.modem.port = 0;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid("daemon.interval_secs", "must be in 1..=86400"))
    );
    Ok(())
}

#[test]
fn test_config_interval_positive_rejects_zero() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.interval_secs = 0;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid("daemon.interval_secs", "must be in 1..=86400"))
    );
    Ok(())
}

#[test]
fn test_config_interval_positive_rejects_negative() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.interval_secs = -1;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid("daemon.interval_secs", "must be in 1..=86400"))
    );
    Ok(())
}

#[test]
fn test_config_interval_rejects_above_max() -> Result<(), Box<dyn Error>> {
    // Arrange — one second past the bounded interval.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.interval_secs = 86_401;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid("daemon.interval_secs", "must be in 1..=86400"))
    );
    Ok(())
}

#[test]
fn test_config_interval_accepts_max() -> Result<(), Box<dyn Error>> {
    // Arrange — the longest interval that cannot overflow a deadline.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.interval_secs = 86_400;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_probe_timeout_positive_rejects_zero() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.probe_timeout_secs = 0;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.probe_timeout_secs",
            "must be greater than 0"
        ))
    );
    Ok(())
}

#[test]
fn test_config_threshold_positive_rejects_zero() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.failure_threshold = 0;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.failure_threshold",
            "must be greater than 0"
        ))
    );
    Ok(())
}

#[test]
fn test_config_cooldown_nonnegative_rejects_negative() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.reboot_cooldown_secs = -1;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.reboot_cooldown_secs",
            "must be greater than or equal to 0"
        ))
    );
    Ok(())
}

#[test]
fn test_config_cooldown_nonnegative_accepts_zero() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.reboot_cooldown_secs = 0;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_api_min_interval_defaults_to_500() {
    // Arrange and act
    let config = DaemonConfig::default();

    // Assert — the API-wide limiter is on at 500 ms unless the operator sets it.
    assert_eq!(config.daemon.api_min_interval_ms, 500);
    assert_eq!(DEFAULT_API_MIN_INTERVAL_MS, 500);
}

#[test]
fn test_config_stuck_cooldown_defaults_to_six_hours() {
    // Arrange and act
    let config = DaemonConfig::default();

    // Assert — a stuck modem is quarantined for six hours unless the operator sets it.
    assert_eq!(config.daemon.stuck_modem_cooldown_secs, 21_600);
    assert_eq!(STUCK_COOLDOWN_DEFAULT_SECS, 21_600);
}

#[test]
fn test_config_api_min_interval_rejects_negative() -> Result<(), Box<dyn Error>> {
    // Arrange — a negative interval that would overflow the conversion.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.api_min_interval_ms = -1;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.api_min_interval_ms",
            "must be in 0..=86400000"
        ))
    );
    Ok(())
}

#[test]
fn test_config_api_min_interval_rejects_above_max() -> Result<(), Box<dyn Error>> {
    // Arrange — one millisecond past the one-day ceiling.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.api_min_interval_ms = MAX_API_MIN_INTERVAL_MS + 1;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.api_min_interval_ms",
            "must be in 0..=86400000"
        ))
    );
    Ok(())
}

#[test]
fn test_config_api_min_interval_accepts_zero() -> Result<(), Box<dyn Error>> {
    // Arrange — zero disables the limiter.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.api_min_interval_ms = 0;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_api_min_interval_accepts_max() -> Result<(), Box<dyn Error>> {
    // Arrange — the longest interval that the schema allows.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.api_min_interval_ms = MAX_API_MIN_INTERVAL_MS;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_stuck_cooldown_rejects_negative() -> Result<(), Box<dyn Error>> {
    // Arrange — a negative cooldown that would move the deadline backwards.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.stuck_modem_cooldown_secs = -1;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.stuck_modem_cooldown_secs",
            "must be in 0..=2592000"
        ))
    );
    Ok(())
}

#[test]
fn test_config_stuck_cooldown_rejects_above_max() -> Result<(), Box<dyn Error>> {
    // Arrange — one second past the 30-day ceiling.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.stuck_modem_cooldown_secs = MAX_STUCK_COOLDOWN_SECS + 1;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.stuck_modem_cooldown_secs",
            "must be in 0..=2592000"
        ))
    );
    Ok(())
}

#[test]
fn test_config_stuck_cooldown_accepts_zero() -> Result<(), Box<dyn Error>> {
    // Arrange — zero disables the quarantine.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.stuck_modem_cooldown_secs = 0;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_stuck_cooldown_accepts_max() -> Result<(), Box<dyn Error>> {
    // Arrange — the longest cooldown that the schema allows.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.stuck_modem_cooldown_secs = MAX_STUCK_COOLDOWN_SECS;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_api_min_interval_patch_applies() -> Result<(), Box<dyn Error>> {
    // Arrange — a patch that disables the limiter.
    let dir = TempDir::new()?;
    let current = valid_config(dir.path());
    let patch = parse_patch(&json!({"daemon": {"api_min_interval_ms": 0}}))?;

    // Act
    let update = update_from_patch(&current, &patch)?;

    // Assert — only the interval moved, and the pacer that is baked into the
    // client at startup needs a restart.
    assert_eq!(update.config.daemon.api_min_interval_ms, 0);
    assert_eq!(
        update.config.daemon.interval_secs,
        current.daemon.interval_secs
    );
    assert!(update.restart_required);
    Ok(())
}

#[test]
fn test_config_api_min_interval_same_value_needs_no_restart() -> Result<(), Box<dyn Error>> {
    // Arrange — a patch that repeats the current pacing value.
    let dir = TempDir::new()?;
    let current = valid_config(dir.path());
    let patch = parse_patch(&json!({
        "daemon": {"api_min_interval_ms": current.daemon.api_min_interval_ms}
    }))?;

    // Act
    let update = update_from_patch(&current, &patch)?;

    // Assert — nothing moved, so no restart is requested.
    assert_eq!(
        update.config.daemon.api_min_interval_ms,
        current.daemon.api_min_interval_ms
    );
    assert!(!update.restart_required);
    Ok(())
}

#[test]
fn test_config_stuck_cooldown_patch_applies() -> Result<(), Box<dyn Error>> {
    // Arrange — a patch that disables the quarantine.
    let dir = TempDir::new()?;
    let current = valid_config(dir.path());
    let patch = parse_patch(&json!({"daemon": {"stuck_modem_cooldown_secs": 0}}))?;

    // Act
    let update = update_from_patch(&current, &patch)?;

    // Assert — only the cooldown moved.
    assert_eq!(update.config.daemon.stuck_modem_cooldown_secs, 0);
    assert_eq!(
        update.config.daemon.reboot_cooldown_secs,
        current.daemon.reboot_cooldown_secs
    );
    assert!(!update.restart_required);
    Ok(())
}

#[test]
fn test_config_api_min_interval_template_has_commented_key() {
    // Arrange
    let config = DaemonConfig::default();

    // Act
    let text = template(&config);
    let parsed = toml::from_str::<DaemonConfig>(&text).expect("the template parses");

    // Assert — the documented comment and key round-trip to the default.
    assert!(text.contains(
        "# Space each modem API request by at least this many milliseconds; 0 disables the limit."
    ));
    assert!(text.contains("api_min_interval_ms = 500"));
    assert_eq!(parsed, config);
}

#[test]
fn test_config_stuck_cooldown_template_has_commented_key() {
    // Arrange
    let config = DaemonConfig::default();

    // Act
    let text = template(&config);
    let parsed = toml::from_str::<DaemonConfig>(&text).expect("the template parses");

    // Assert — the documented comment and key round-trip to the default.
    assert!(text.contains(
        "# Wait this many seconds before retrying a stuck modem API; 0 disables the quarantine."
    ));
    assert!(text.contains("stuck_modem_cooldown_secs = 21600"));
    assert_eq!(parsed, config);
}

#[test]
fn test_config_changed_fields_names_api_min_interval() {
    // Arrange — one update that moves only the API interval.
    let base = DaemonConfig::default();
    let mut updated = base.clone();
    updated.daemon.api_min_interval_ms = 0;

    // Act
    let fields = changed_fields(&base, &updated);

    // Assert
    assert_eq!(fields, vec!["daemon.api_min_interval_ms"]);
}

#[test]
fn test_config_changed_fields_names_stuck_cooldown() {
    // Arrange — one update that moves only the stuck cooldown.
    let base = DaemonConfig::default();
    let mut updated = base.clone();
    updated.daemon.stuck_modem_cooldown_secs = 0;

    // Act
    let fields = changed_fields(&base, &updated);

    // Assert
    assert_eq!(fields, vec!["daemon.stuck_modem_cooldown_secs"]);
}

#[test]
fn test_config_scheduled_defaults_to_zero() {
    // Arrange and act
    let config = DaemonConfig::default();

    // Assert — the timer is off unless the operator sets it.
    assert_eq!(config.daemon.scheduled_reboot_secs, 0);
    assert_eq!(DEFAULT_SCHEDULED_REBOOT_SECS, 0);
}

#[test]
fn test_config_scheduled_nonnegative_rejects_negative() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.scheduled_reboot_secs = -1;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.scheduled_reboot_secs",
            "must be in 0..=2592000"
        ))
    );
    Ok(())
}

#[test]
fn test_config_scheduled_rejects_above_max() -> Result<(), Box<dyn Error>> {
    // Arrange — one second past the 30-day ceiling.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.scheduled_reboot_secs = MAX_SCHEDULED_REBOOT_SECS + 1;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.scheduled_reboot_secs",
            "must be in 0..=2592000"
        ))
    );
    Ok(())
}

#[test]
fn test_config_scheduled_accepts_max() -> Result<(), Box<dyn Error>> {
    // Arrange — the longest timer that the schema allows.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.scheduled_reboot_secs = MAX_SCHEDULED_REBOOT_SECS;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_scheduled_patch_applies() -> Result<(), Box<dyn Error>> {
    // Arrange — a patch that arms the periodic timer.
    let dir = TempDir::new()?;
    let current = valid_config(dir.path());
    let patch = parse_patch(&json!({"daemon": {"scheduled_reboot_secs": 3600}}))?;

    // Act
    let update = update_from_patch(&current, &patch)?;

    // Assert — only the timer moved.
    assert_eq!(update.config.daemon.scheduled_reboot_secs, 3600);
    assert_eq!(
        update.config.daemon.interval_secs,
        current.daemon.interval_secs
    );
    assert!(!update.restart_required);
    Ok(())
}

#[test]
fn test_config_scheduled_template_has_commented_key() {
    // Arrange
    let config = DaemonConfig::default();

    // Act
    let text = template(&config);
    let parsed = toml::from_str::<DaemonConfig>(&text).expect("the template parses");

    // Assert — the documented comment and key round-trip to the defaults.
    assert!(
        text.contains("# Reboot the modem every N seconds; the timer is checked once per cycle,")
    );
    assert!(text.contains("# so the effective cadence is max(interval_secs, N). 0 disables it."));
    assert!(text.contains("scheduled_reboot_secs = 0"));
    assert_eq!(parsed, config);
}

#[test]
fn test_config_weekly_weekday_without_time_is_invalid() -> Result<(), Box<dyn Error>> {
    // Arrange — only the weekday is set.
    let dir = TempDir::new()?;
    let config = weekly_config(dir.path(), "Sat", "");

    // Act
    let result = config.validate();

    // Assert — the error names the missing time.
    assert_eq!(
        result,
        Err(invalid(
            "daemon.scheduled_reboot_time",
            "must be set with daemon.scheduled_reboot_weekday"
        ))
    );
    Ok(())
}

#[test]
fn test_config_weekly_time_without_weekday_is_invalid() -> Result<(), Box<dyn Error>> {
    // Arrange — only the time is set.
    let dir = TempDir::new()?;
    let config = weekly_config(dir.path(), "", "03:00");

    // Act
    let result = config.validate();

    // Assert — the error names the missing weekday.
    assert_eq!(
        result,
        Err(invalid(
            "daemon.scheduled_reboot_weekday",
            "must be set with daemon.scheduled_reboot_time"
        ))
    );
    Ok(())
}

#[test]
fn test_config_weekly_accepts_abbreviated_weekday() -> Result<(), Box<dyn Error>> {
    // Arrange — a three-letter weekday.
    let dir = TempDir::new()?;
    let config = weekly_config(dir.path(), "Sat", "03:00");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_weekly_accepts_full_weekday() -> Result<(), Box<dyn Error>> {
    // Arrange — a full English weekday in lower case.
    let dir = TempDir::new()?;
    let config = weekly_config(dir.path(), "saturday", "03:00");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_weekly_weekday_is_case_insensitive() -> Result<(), Box<dyn Error>> {
    // Arrange — an upper-case weekday.
    let dir = TempDir::new()?;
    let config = weekly_config(dir.path(), "SAT", "03:00");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_weekly_rejects_unknown_weekday() -> Result<(), Box<dyn Error>> {
    // Arrange — a word that names no weekday.
    let dir = TempDir::new()?;
    let config = weekly_config(dir.path(), "someday", "03:00");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.scheduled_reboot_weekday",
            "must be mon..sun or a full English weekday name, not \"someday\""
        ))
    );
    Ok(())
}

#[test]
fn test_config_weekly_accepts_zero_padded_time() -> Result<(), Box<dyn Error>> {
    // Arrange — the strict two-digit hour form.
    let dir = TempDir::new()?;
    let config = weekly_config(dir.path(), "Sat", "03:00");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_weekly_rejects_single_digit_hour() -> Result<(), Box<dyn Error>> {
    // Arrange — the strict form rejects a one-digit hour.
    let dir = TempDir::new()?;
    let config = weekly_config(dir.path(), "Sat", "3:00");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.scheduled_reboot_time",
            "must be HH:MM in 00:00..=23:59, not \"3:00\""
        ))
    );
    Ok(())
}

#[test]
fn test_config_weekly_rejects_hour_24() -> Result<(), Box<dyn Error>> {
    // Arrange — the hour range ends at 23.
    let dir = TempDir::new()?;
    let config = weekly_config(dir.path(), "Sat", "24:00");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.scheduled_reboot_time",
            "must be HH:MM in 00:00..=23:59, not \"24:00\""
        ))
    );
    Ok(())
}

#[test]
fn test_config_weekly_rejects_minute_60() -> Result<(), Box<dyn Error>> {
    // Arrange — the minute range ends at 59.
    let dir = TempDir::new()?;
    let config = weekly_config(dir.path(), "Sat", "03:60");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.scheduled_reboot_time",
            "must be HH:MM in 00:00..=23:59, not \"03:60\""
        ))
    );
    Ok(())
}

#[test]
fn test_config_weekly_rejects_interval_with_weekly_schedule() -> Result<(), Box<dyn Error>> {
    // Arrange — both reboot timers would fire.
    let dir = TempDir::new()?;
    let mut config = weekly_config(dir.path(), "Sat", "03:00");
    config.daemon.scheduled_reboot_secs = 3_600;

    // Act
    let result = config.validate();

    // Assert — one configuration must not name two timers.
    assert_eq!(
        result,
        Err(invalid(
            "daemon.scheduled_reboot_secs",
            "must be 0 when daemon.scheduled_reboot_weekday and daemon.scheduled_reboot_time are set"
        ))
    );
    Ok(())
}

#[test]
fn test_config_weekly_accepts_weekly_with_zero_interval() -> Result<(), Box<dyn Error>> {
    // Arrange — the weekly timer replaces the disabled seconds timer.
    let dir = TempDir::new()?;
    let config = weekly_config(dir.path(), "Sat", "03:00");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_weekly_patch_applies_both_keys() -> Result<(), Box<dyn Error>> {
    // Arrange — a patch that arms the weekly schedule.
    let dir = TempDir::new()?;
    let current = valid_config(dir.path());
    let patch = parse_patch(&json!({
        "daemon": {"scheduled_reboot_weekday": "Sat", "scheduled_reboot_time": "03:00"}
    }))?;

    // Act
    let update = update_from_patch(&current, &patch)?;

    // Assert
    assert_eq!(update.config.daemon.scheduled_reboot_weekday, "Sat");
    assert_eq!(update.config.daemon.scheduled_reboot_time, "03:00");
    assert_eq!(
        update.config.daemon.scheduled_reboot_secs,
        current.daemon.scheduled_reboot_secs
    );
    assert!(!update.restart_required);
    Ok(())
}

#[test]
fn test_config_weekly_template_has_commented_keys() {
    // Arrange
    let mut config = DaemonConfig::default();
    config.daemon.scheduled_reboot_weekday = "Sat".to_owned();
    config.daemon.scheduled_reboot_time = "03:00".to_owned();

    // Act
    let text = template(&config);
    let parsed = toml::from_str::<DaemonConfig>(&text).expect("the template parses");

    // Assert — both commented keys round-trip.
    assert!(text.contains("scheduled_reboot_weekday = \"Sat\""));
    assert!(text.contains("scheduled_reboot_time = \"03:00\""));
    assert_eq!(parsed, config);
}

#[test]
fn test_config_weekly_changed_fields_names_both_keys() -> Result<(), Box<dyn Error>> {
    // Arrange — one update that arms both weekly keys.
    let dir = TempDir::new()?;
    let base = valid_config(dir.path());
    let mut updated = base.clone();
    updated.daemon.scheduled_reboot_weekday = "Sat".to_owned();
    updated.daemon.scheduled_reboot_time = "03:00".to_owned();

    // Act
    let fields = changed_fields(&base, &updated);

    // Assert
    assert_eq!(
        fields,
        vec![
            "daemon.scheduled_reboot_weekday",
            "daemon.scheduled_reboot_time"
        ]
    );
    Ok(())
}

#[test]
fn test_config_cap_positive_rejects_zero() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.max_reboots_per_run = 0;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.max_reboots_per_run",
            "must be greater than 0"
        ))
    );
    Ok(())
}

#[test]
fn test_config_interface_auto_or_exists_accepts_auto() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.interface = "auto".to_owned();

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_interface_auto_or_exists_accepts_existing() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    let interface = if_addrs::get_if_addrs()
        .expect("the host enumerates its interfaces")
        .into_iter()
        .next()
        .expect("the host has at least one interface")
        .name;
    config.daemon.interface = interface;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_interface_auto_or_exists_rejects_unknown() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.daemon.interface = "definitely-not-an-interface0".to_owned();

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "daemon.interface",
            "must be \"auto\" or an existing interface"
        ))
    );
    Ok(())
}

#[test]
fn test_config_host_required_rejects_empty() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.host = String::new();

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "modem.host",
            "must not be empty; run `sagemcom-daemon init` to write a template"
        ))
    );
    Ok(())
}

#[test]
fn test_config_host_required_rejects_whitespace() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.host = "   ".to_owned();

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "modem.host",
            "must not be empty; run `sagemcom-daemon init` to write a template"
        ))
    );
    Ok(())
}

#[test]
fn test_config_default_requires_host() {
    // Arrange
    let config = DaemonConfig::default();

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "modem.host",
            "must not be empty; run `sagemcom-daemon init` to write a template"
        ))
    );
}

#[test]
fn test_config_port_range_rejects_zero() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.port = 0;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Err(invalid("modem.port", "must be in 1..=65535")));
    Ok(())
}

#[test]
fn test_config_port_range_rejects_above_max() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.port = 65_536;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Err(invalid("modem.port", "must be in 1..=65535")));
    Ok(())
}

#[test]
fn test_config_port_range_accepts_one() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.port = 1;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_port_range_accepts_max() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.port = 65_535;

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_user_nonempty_rejects_empty() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.user = String::new();

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Err(invalid("modem.user", "must not be empty")));
    Ok(())
}

#[test]
fn test_config_user_nonempty_rejects_whitespace() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.user = " ".to_owned();

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Err(invalid("modem.user", "must not be empty")));
    Ok(())
}

#[test]
fn test_config_sites_nonempty_rejects_empty() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.probes.sites = Vec::new();

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Err(invalid("probes.sites", "must not be empty")));
    Ok(())
}

#[test]
fn test_config_sites_nonempty_accepts_defaults() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let config = valid_config(dir.path());

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_sites_absolute_url_required() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.probes.sites = vec!["example.com".to_owned()];

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "probes.sites",
            "example.com is not an absolute http or https URL"
        ))
    );
    Ok(())
}

#[test]
fn test_config_sites_scheme_must_be_http() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.probes.sites = vec!["ftp://example.com".to_owned()];

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "probes.sites",
            "ftp://example.com is not an absolute http or https URL"
        ))
    );
    Ok(())
}

#[test]
fn test_config_sites_authority_required() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.probes.sites = vec!["https://".to_owned()];

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "probes.sites",
            "https:// is not an absolute http or https URL"
        ))
    );
    Ok(())
}

#[test]
fn test_config_sites_rejects_whitespace_in_authority() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.probes.sites = vec!["https://exa mple.com".to_owned()];

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "probes.sites",
            "https://exa mple.com is not an absolute http or https URL"
        ))
    );
    Ok(())
}

#[test]
fn test_config_sites_accepts_http_path() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.probes.sites = vec!["http://192.168.1.1/status".to_owned()];

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_sites_cap_rejects_too_many() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.probes.sites = vec!["https://example.com".to_owned(); 17];

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid("probes.sites", "must hold at most 16 entries"))
    );
    Ok(())
}

#[test]
fn test_config_sites_cap_accepts_sixteen() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.probes.sites = vec!["https://example.com".to_owned(); 16];

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_sites_length_rejects_too_long() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.probes.sites = vec![format!("https://example.com/{}", "a".repeat(2_048))];

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "probes.sites",
            "each URL must be at most 2048 characters"
        ))
    );
    Ok(())
}

#[test]
fn test_config_socket_parent_rejects_world_accessible() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    let parent = dir.path().join("open");
    fs::create_dir(&parent)?;
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755))?;
    config.control.socket_path = parent.join("daemon.sock");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid(
            "control.socket_path",
            "parent must be private (mode 0700)"
        ))
    );
    Ok(())
}

#[test]
fn test_config_socket_parent_accepts_private() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    let parent = dir.path().join("closed");
    fs::create_dir(&parent)?;
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700))?;
    config.control.socket_path = parent.join("daemon.sock");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_socket_parent_accepts_missing() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.control.socket_path = dir.path().join("absent/daemon.sock");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_socket_parent_rejects_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    let file = dir.path().join("not-a-directory");
    fs::write(&file, "x")?;
    config.control.socket_path = file.join("daemon.sock");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(
        result,
        Err(invalid("control.socket_path", "parent must be a directory"))
    );
    Ok(())
}

#[test]
fn test_config_socket_parent_rejects_unreadable_path() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    let file = dir.path().join("not-a-directory");
    fs::write(&file, "x")?;
    config.control.socket_path = file.join("child/daemon.sock");

    // Act
    let result = config.validate();

    // Assert
    assert!(matches!(
        result,
        Err(ConfigError::Invalid {
            field: "control.socket_path",
            ..
        })
    ));
    Ok(())
}

#[test]
fn test_config_socket_path_without_parent_is_accepted() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.control.socket_path = PathBuf::from("/");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_socket_relative_path_is_accepted() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.control.socket_path = PathBuf::from("daemon.sock");

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_socket_path_rejects_overlong() -> Result<(), Box<dyn Error>> {
    // Arrange — a file name that pushes the path past the platform ceiling.
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.control.socket_path = config.control.socket_path.with_file_name("a".repeat(200));

    // Act
    let result = config.validate();

    // Assert — the field is named, so a PUT returns a 400 for it.
    let Err(ConfigError::Invalid { field, message }) = result else {
        panic!("an over-long socket path must be refused");
    };
    assert_eq!(field, "control.socket_path");
    assert!(message.contains("at most"), "message: {message}");
    Ok(())
}

#[test]
fn test_config_toml_string_escapes_special_characters() {
    // Arrange
    let value = "a\"b\\c\nd\re\tf\u{1}g";

    // Act
    let encoded = super::toml_string(value);

    // Assert
    assert_eq!(encoded, "\"a\\\"b\\\\c\\nd\\re\\tf\\u0001g\"");
}

#[test]
fn test_config_unknown_key_rejected() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "[daemon]\nbogus = 1\n")?;

    // Act
    let result = load_config(&path);

    // Assert
    assert!(matches!(result, Err(ConfigError::Parse { .. })));
    Ok(())
}

#[test]
fn test_config_unknown_top_level_key_rejected() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "bogus = 1\n")?;

    // Act
    let result = load_config(&path);

    // Assert
    assert!(matches!(result, Err(ConfigError::Parse { .. })));
    Ok(())
}

#[test]
fn test_config_old_max_reboots_per_day_key_rejected() -> Result<(), Box<dyn Error>> {
    // Arrange — the retired spelling must not be accepted after the rename.
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "[daemon]\nmax_reboots_per_day = 4\n")?;

    // Act
    let result = load_config(&path);

    // Assert — the strict loader rejects the old key and names it.
    assert!(matches!(
        result,
        Err(ConfigError::Parse { message, .. }) if message.contains("max_reboots_per_day")
    ));
    Ok(())
}

#[test]
fn test_config_load_missing_file_uses_defaults() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("absent.toml");

    // Act
    let loaded: LoadedConfig = load_config(&path)?;

    // Assert
    assert_eq!(loaded.config, DaemonConfig::default());
    assert!(loaded.used_defaults);
    Ok(())
}

#[test]
fn test_config_load_reads_the_modem_host() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "[modem]\nhost = \"10.0.0.1\"\n")?;

    // Act
    let loaded = load_config(&path)?;

    // Assert
    assert_eq!(loaded.config.modem.host, "10.0.0.1");
    assert_eq!(loaded.config.daemon.interval_secs, 60);
    assert!(!loaded.used_defaults);
    Ok(())
}

#[test]
fn test_config_load_empty_file_uses_defaults() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "")?;

    // Act
    let loaded = load_config(&path)?;

    // Assert
    assert_eq!(loaded.config, DaemonConfig::default());
    assert!(!loaded.used_defaults);
    Ok(())
}

#[test]
fn test_config_load_rejects_malformed_toml() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "this is not toml = = =")?;

    // Act
    let result = load_config(&path);

    // Assert
    assert!(matches!(result, Err(ConfigError::Parse { .. })));
    Ok(())
}

#[test]
fn test_config_load_read_error_for_directory() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;

    // Act
    let result = load_config(dir.path());

    // Assert
    assert!(matches!(result, Err(ConfigError::Read { .. })));
    Ok(())
}

#[test]
fn test_config_config_path_uses_flag() {
    // Arrange
    let flag = Path::new("/tmp/daemon.toml");

    // Act
    let result = resolve_config_path(Some(flag), &no_env);

    // Assert
    assert_eq!(result, Some(PathBuf::from("/tmp/daemon.toml")));
}

#[test]
fn test_config_config_path_uses_xdg_config_home() {
    // Arrange
    let env = |name: &str| match name {
        "XDG_CONFIG_HOME" => Some("/xdg".to_owned()),
        "HOME" => Some("/home/ada".to_owned()),
        _ => None,
    };

    // Act
    let result = default_config_path(&env);

    // Assert
    assert_eq!(result, Some(PathBuf::from("/xdg/sagemcom/daemon.toml")));
}

#[test]
fn test_config_config_path_falls_back_to_home() {
    // Arrange
    let env = |name: &str| match name {
        "HOME" => Some("/home/ada".to_owned()),
        _ => None,
    };

    // Act
    let result = default_config_path(&env);

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/home/ada/.config/sagemcom/daemon.toml"))
    );
}

#[test]
fn test_config_config_path_ignores_empty_xdg() {
    // Arrange
    let env = |name: &str| match name {
        "XDG_CONFIG_HOME" => Some(String::new()),
        "HOME" => Some("/home/ada".to_owned()),
        _ => None,
    };

    // Act
    let result = default_config_path(&env);

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/home/ada/.config/sagemcom/daemon.toml"))
    );
}

#[test]
fn test_config_config_path_is_none_without_home() {
    // Act
    let result = default_config_path(&no_env);

    // Assert
    assert_eq!(result, None);
}

#[test]
fn test_config_default_socket_path_macos() {
    // Arrange
    let env = |name: &str| match name {
        "HOME" => Some("/Users/ada".to_owned()),
        _ => None,
    };

    // Act
    let result = default_socket_path(Platform::MacOs, &env);

    // Assert
    assert_eq!(
        result,
        PathBuf::from("/Users/ada/Library/Application Support/sagemcom/daemon.sock")
    );
}

#[test]
fn test_config_default_socket_path_macos_without_home() {
    // Act
    let result = default_socket_path(Platform::MacOs, &no_env);

    // Assert
    assert_eq!(result, PathBuf::from("/tmp/sagemcom-daemon.sock"));
}

#[test]
fn test_config_default_socket_path_linux_uses_xdg() {
    // Arrange
    let env = |name: &str| match name {
        "XDG_RUNTIME_DIR" => Some("/run/user/501".to_owned()),
        _ => None,
    };

    // Act
    let result = default_socket_path(Platform::Linux, &env);

    // Assert
    assert_eq!(result, PathBuf::from("/run/user/501/sagemcom-daemon.sock"));
}

#[test]
fn test_config_default_socket_path_linux_without_xdg() {
    // Arrange
    let env = |name: &str| match name {
        "HOME" => Some("/home/ada".to_owned()),
        _ => None,
    };

    // Act
    let result = default_socket_path(Platform::Linux, &env);

    // Assert
    assert_eq!(
        result,
        PathBuf::from("/home/ada/.local/state/sagemcom/daemon.sock")
    );
}

#[test]
fn test_config_default_socket_path_linux_without_xdg_or_home() {
    // Act
    let result = default_socket_path(Platform::Linux, &no_env);

    // Assert
    assert_eq!(result, PathBuf::from("/tmp/sagemcom-daemon.sock"));
}

#[test]
fn test_config_default_socket_path_linux_without_xdg_validates() -> Result<(), Box<dyn Error>> {
    // Arrange
    let home = TempDir::new()?;
    let home_text = home
        .path()
        .to_str()
        .expect("the temporary path is UTF-8")
        .to_owned();
    let env = move |name: &str| match name {
        "HOME" => Some(home_text.clone()),
        _ => None,
    };
    let mut config = DaemonConfig::default();
    config.modem.host = "192.168.1.1".to_owned();
    config.control.socket_path = default_socket_path(Platform::Linux, &env);

    // Act
    let result = config.validate();

    // Assert
    assert_eq!(result, Ok(()));
    Ok(())
}

#[test]
fn test_config_default_env_file_uses_home() {
    // Arrange
    let env = |name: &str| match name {
        "HOME" => Some("/home/ada".to_owned()),
        _ => None,
    };

    // Act
    let result = default_env_file(&env);

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/home/ada/.config/sagemcom/.env"))
    );
}

#[test]
fn test_config_missing_secret_exits_three() {
    // Act
    let result = load_secret(&no_env, None);

    // Assert
    assert_eq!(
        result.expect_err("no source holds a password"),
        SecretError::Missing
    );
    assert_eq!(crate::cli::ExitStatus::Authentication.code(), 3);
}

#[test]
fn test_config_secret_prefers_password_env() {
    // Arrange
    let env = |name: &str| match name {
        "SAGEMCOM_PASSWORD" => Some("first".to_owned()),
        "SAGEMCOM_PW" => Some("second".to_owned()),
        _ => None,
    };

    // Act
    let secret = load_secret(&env, None).expect("a password is present");

    // Assert
    assert_eq!(secret.expose_secret(), "first");
}

#[test]
fn test_config_secret_uses_pw_env_when_password_absent() {
    // Arrange
    let env = |name: &str| match name {
        "SAGEMCOM_PW" => Some("second".to_owned()),
        _ => None,
    };

    // Act
    let secret = load_secret(&env, None).expect("a password is present");

    // Assert
    assert_eq!(secret.expose_secret(), "second");
}

#[test]
fn test_config_secret_ignores_empty_password_env() {
    // Arrange
    let env = |name: &str| match name {
        "SAGEMCOM_PASSWORD" => Some(String::new()),
        "SAGEMCOM_PW" => Some("second".to_owned()),
        _ => None,
    };

    // Act
    let secret = load_secret(&env, None).expect("a password is present");

    // Assert
    assert_eq!(secret.expose_secret(), "second");
}

#[test]
fn test_config_secret_reads_env_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join(".env");
    write_private_env(&path, "SAGEMCOM_PASSWORD=from-file\n")?;

    // Act
    let secret = load_secret(&no_env, Some(&path))?;

    // Assert
    assert_eq!(secret.expose_secret(), "from-file");
    Ok(())
}

#[test]
fn test_config_secret_reads_pw_from_env_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join(".env");
    write_private_env(&path, "SAGEMCOM_PW=second-file\n")?;

    // Act
    let secret = load_secret(&no_env, Some(&path))?;

    // Assert
    assert_eq!(secret.expose_secret(), "second-file");
    Ok(())
}

#[test]
fn test_config_secret_skips_empty_file_value() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join(".env");
    write_private_env(&path, "SAGEMCOM_PASSWORD=\nSAGEMCOM_PW=second-file\n")?;

    // Act
    let secret = load_secret(&no_env, Some(&path))?;

    // Assert
    assert_eq!(secret.expose_secret(), "second-file");
    Ok(())
}

#[test]
fn test_config_secret_parses_quotes_and_comments() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join(".env");
    write_private_env(
        &path,
        "# a comment\r\n\r\nSAGEMCOM_PASSWORD=\"s3cr3t value\"\r\n",
    )?;

    // Act
    let secret = load_secret(&no_env, Some(&path))?;

    // Assert
    assert_eq!(secret.expose_secret(), "s3cr3t value");
    Ok(())
}

#[test]
fn test_config_secret_parses_single_quotes() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join(".env");
    write_private_env(&path, "SAGEMCOM_PASSWORD='single value'\n")?;

    // Act
    let secret = load_secret(&no_env, Some(&path))?;

    // Assert
    assert_eq!(secret.expose_secret(), "single value");
    Ok(())
}

#[test]
fn test_config_secret_skips_line_without_equals() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join(".env");
    write_private_env(&path, "SAGEMCOM_PASSWORD\nSAGEMCOM_PW=good\n")?;

    // Act
    let secret = load_secret(&no_env, Some(&path))?;

    // Assert
    assert_eq!(secret.expose_secret(), "good");
    Ok(())
}

#[test]
fn test_config_secret_skips_empty_key() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join(".env");
    write_private_env(&path, "=value\nSAGEMCOM_PASSWORD=good\n")?;

    // Act
    let secret = load_secret(&no_env, Some(&path))?;

    // Assert
    assert_eq!(secret.expose_secret(), "good");
    Ok(())
}

#[test]
fn test_config_secret_env_wins_over_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join(".env");
    write_private_env(&path, "SAGEMCOM_PASSWORD=from-file\n")?;
    let env = |name: &str| match name {
        "SAGEMCOM_PASSWORD" => Some("from-env".to_owned()),
        _ => None,
    };

    // Act
    let secret = load_secret(&env, Some(&path))?;

    // Assert
    assert_eq!(secret.expose_secret(), "from-env");
    Ok(())
}

#[test]
fn test_config_secret_missing_explicit_env_file_is_an_error() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("absent.env");

    // Act
    let result = load_secret(&no_env, Some(&path));

    // Assert
    assert!(matches!(result, Err(SecretError::ReadEnvFile { .. })));
    Ok(())
}

#[test]
fn test_config_secret_explicit_env_file_directory_is_an_error() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;

    // Act
    let result = load_secret(&no_env, Some(dir.path()));

    // Assert
    assert!(matches!(result, Err(SecretError::ReadEnvFile { .. })));
    Ok(())
}

#[test]
fn test_config_secret_env_file_rejects_group_or_other_access() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join(".env");
    fs::write(&path, "SAGEMCOM_PASSWORD=from-file\n")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;

    // Act
    let result = load_secret(&no_env, Some(&path));

    // Assert
    assert_eq!(
        result.expect_err("the loose env file is rejected"),
        SecretError::LooseEnvFile { path }
    );
    Ok(())
}

#[test]
fn test_config_secret_default_env_file_rejects_group_or_other_access() -> Result<(), Box<dyn Error>>
{
    // Arrange
    let home = TempDir::new()?;
    let config_dir = home.path().join(".config/sagemcom");
    fs::create_dir_all(&config_dir)?;
    let path = config_dir.join(".env");
    fs::write(&path, "SAGEMCOM_PASSWORD=from-file\n")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640))?;
    let home_text = home
        .path()
        .to_str()
        .expect("the temporary path is UTF-8")
        .to_owned();
    let env = move |name: &str| match name {
        "HOME" => Some(home_text.clone()),
        _ => None,
    };

    // Act
    let result = load_secret(&env, None);

    // Assert
    assert_eq!(
        result.expect_err("the loose env file is rejected"),
        SecretError::LooseEnvFile { path }
    );
    Ok(())
}

#[test]
fn test_config_secret_default_env_file_missing_is_not_an_error() {
    // Arrange
    let env = |name: &str| match name {
        "HOME" => Some("/nonexistent-home-for-test".to_owned()),
        _ => None,
    };

    // Act
    let result = load_secret(&env, None);

    // Assert
    assert_eq!(
        result.expect_err("no env file exists"),
        SecretError::Missing
    );
}

#[test]
fn test_config_secret_debug_redacts_value() {
    // Arrange
    let env = |name: &str| match name {
        "SAGEMCOM_PASSWORD" => Some("hunter2".to_owned()),
        _ => None,
    };

    // Act
    let secret = load_secret(&env, None).expect("a password is present");
    let debug = format!("{secret:?}");

    // Assert
    assert!(!debug.contains("hunter2"));
    assert!(debug.contains("REDACTED"));
}

#[test]
fn test_config_init_writes_commented_template() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");

    // Act
    init_config(&path, false)?;
    let text = fs::read_to_string(&path)?;

    // Assert
    assert!(text.starts_with('#'));
    assert!(text.contains("host = \"\""));
    assert!(!text.contains("password ="));
    Ok(())
}

#[test]
fn test_config_init_template_parses_to_defaults() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");

    // Act
    init_config(&path, false)?;
    let loaded = load_config(&path)?;

    // Assert
    assert_eq!(loaded.config, DaemonConfig::default());
    assert!(!loaded.used_defaults);
    Ok(())
}

#[test]
fn config_init_sets_mode_0644() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");

    // Act
    init_config(&path, false)?;

    // Assert
    let mode = fs::metadata(&path)?.permissions().mode() & 0o777;
    assert_eq!(mode, 0o644);
    Ok(())
}

#[test]
fn config_init_force_resets_the_mode_to_0644() -> Result<(), Box<dyn Error>> {
    // Arrange — an existing file with a restrictive mode.
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "original\n")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;

    // Act
    init_config(&path, true)?;

    // Assert — init does not inherit the process umask or the old mode.
    let mode = fs::metadata(&path)?.permissions().mode() & 0o777;
    assert_eq!(mode, 0o644);
    Ok(())
}

#[test]
fn test_config_init_creates_parent_directories() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("nested/sagemcom/daemon.toml");

    // Act
    init_config(&path, false)?;

    // Assert
    assert!(path.is_file());
    Ok(())
}

#[test]
fn test_config_init_refuses_existing_without_force() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "original\n")?;

    // Act
    let result = init_config(&path, false);

    // Assert
    assert_eq!(result, Err(InitError::AlreadyExists { path }));
    Ok(())
}

#[test]
fn test_config_init_refusal_keeps_the_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "original\n")?;

    // Act
    let result = init_config(&path, false);

    // Assert
    assert_eq!(result, Err(InitError::AlreadyExists { path: path.clone() }));
    assert_eq!(fs::read_to_string(&path)?, "original\n");
    Ok(())
}

#[test]
fn test_config_init_force_overwrites() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "original\n")?;

    // Act
    init_config(&path, true)?;
    let text = fs::read_to_string(&path)?;

    // Assert
    assert!(text.starts_with('#'));
    Ok(())
}

#[test]
fn test_config_init_write_error_is_reported() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;

    // Act
    let result = init_config(dir.path(), true);

    // Assert
    assert!(matches!(result, Err(InitError::Write { .. })));
    Ok(())
}

#[test]
fn test_config_init_parent_error_is_reported() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "x")?;
    let path = blocker.join("daemon.toml");

    // Act
    let result = init_config(&path, false);

    // Assert
    assert!(matches!(result, Err(InitError::Write { .. })));
    Ok(())
}

#[test]
fn test_config_patch_one_field_changes_only_that_field() -> Result<(), Box<dyn Error>> {
    // Arrange — a valid configuration and a patch that changes one interval.
    let dir = TempDir::new()?;
    let current = valid_config(dir.path());
    let patch = parse_patch(&json!({"daemon": {"interval_secs": 30}}))?;

    // Act
    let update = update_from_patch(&current, &patch)?;

    // Assert — only the interval moved; every other field is untouched.
    assert_eq!(update.config.daemon.interval_secs, 30);
    assert_eq!(
        update.config.daemon.probe_timeout_secs,
        current.daemon.probe_timeout_secs
    );
    assert_eq!(
        update.config.daemon.failure_threshold,
        current.daemon.failure_threshold
    );
    assert_eq!(update.config.modem, current.modem);
    assert_eq!(update.config.probes, current.probes);
    assert_eq!(update.config.control, current.control);
    assert!(!update.restart_required);
    Ok(())
}

#[test]
fn test_config_patch_rejects_null_naming_the_path() {
    // Arrange — a null anywhere is rejected before the typed parse.
    let cases = [
        (json!({"daemon": null}), "daemon"),
        (json!({"probes": {"sites": [null]}}), "probes.sites[0]"),
        (
            json!({"probes": {"sites": ["https://example.com", null]}}),
            "probes.sites[1]",
        ),
    ];

    for (body, path) in cases {
        // Act
        let error = parse_patch(&body).expect_err("a null is rejected");

        // Assert — the error names the JSON path of the null.
        assert_eq!(error.field.as_deref(), Some(path), "body: {body}");
        assert!(
            error.message.contains("must not be null"),
            "unexpected message: {}",
            error.message
        );
    }
}

#[test]
fn test_config_patch_rejects_unknown_nested_key() {
    // Arrange — an unknown key at the top level and inside a section.
    let cases = [
        (json!({"bogus": 1}), "bogus"),
        (json!({"daemon": {"bogus": 1}}), "daemon.bogus"),
        (json!({"control": {"bogus": 1}}), "control.bogus"),
    ];

    for (body, path) in cases {
        // Act
        let error = parse_patch(&body).expect_err("an unknown key is rejected");

        // Assert — the error names the unknown key's path.
        assert_eq!(error.field.as_deref(), Some(path), "body: {body}");
    }
}

#[test]
fn test_config_patch_invalid_value_names_the_field() -> Result<(), Box<dyn Error>> {
    // Arrange — a value that passes the schema but fails validation.
    let dir = TempDir::new()?;
    let current = valid_config(dir.path());
    let patch = parse_patch(&json!({"daemon": {"interval_secs": 0}}))?;

    // Act
    let error = update_from_patch(&current, &patch).expect_err("zero is invalid");

    // Assert — the whole-config validation names the field.
    assert_eq!(error.field.as_deref(), Some("daemon.interval_secs"));
    assert_eq!(error.message, "must be in 1..=86400");
    Ok(())
}

#[test]
fn test_config_patch_weekday_alone_is_rejected() -> Result<(), Box<dyn Error>> {
    // Arrange — a patch that arms only half of the weekly pair.
    let dir = TempDir::new()?;
    let current = valid_config(dir.path());
    let patch = parse_patch(&json!({"daemon": {"scheduled_reboot_weekday": "Sat"}}))?;

    // Act
    let error = update_from_patch(&current, &patch).expect_err("a half pair is rejected");

    // Assert — the merged configuration names the missing half.
    assert_eq!(error.field.as_deref(), Some("daemon.scheduled_reboot_time"));
    assert_eq!(
        error.message,
        "must be set with daemon.scheduled_reboot_weekday"
    );
    Ok(())
}

#[test]
fn test_config_patch_rejects_non_utf8_socket_path() -> Result<(), Box<dyn Error>> {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt as _;

    // Arrange — a socket path that the UTF-8 TOML template cannot hold.
    let dir = TempDir::new()?;
    let current = valid_config(dir.path());
    let patch = ConfigPatch {
        control: Some(ControlPatch {
            socket_path: Some(PathBuf::from(OsString::from_vec(vec![b'/', 0xFF]))),
        }),
        ..ConfigPatch::default()
    };

    // Act
    let error = update_from_patch(&current, &patch).expect_err("a non-UTF-8 path is rejected");

    // Assert — the error names the socket field.
    assert_eq!(error.field.as_deref(), Some("control.socket_path"));
    assert_eq!(error.message, "must be valid UTF-8");
    Ok(())
}

#[test]
fn test_config_put_socket_path_returns_restart_required_without_rebinding()
-> Result<(), Box<dyn Error>> {
    // Arrange — the current binding and a patch that names a new socket path.
    let dir = TempDir::new()?;
    let current = valid_config(dir.path());
    let bound = current.control.socket_path.clone();
    let moved = dir.path().join("moved").join("daemon.sock");
    let patch = parse_patch(&json!({"control": {"socket_path": moved.to_string_lossy()}}))?;

    // Act
    let update = update_from_patch(&current, &patch)?;

    // Assert — the new path is requested and the current binding is unchanged.
    assert!(update.restart_required);
    assert_eq!(update.config.control.socket_path, moved);
    assert_eq!(current.control.socket_path, bound);

    // Act — naming the unchanged path is still a restart signal.
    let same = parse_patch(&json!({"control": {"socket_path": bound.to_string_lossy()}}))?;
    let update = update_from_patch(&current, &same)?;

    // Assert — presence, not a value change, selects the restart.
    assert!(update.restart_required);
    assert_eq!(
        update.config.control.socket_path,
        current.control.socket_path
    );
    Ok(())
}

#[test]
fn test_config_put_creates_a_missing_parent_directory() -> Result<(), Box<dyn Error>> {
    // Arrange — a path whose parent does not exist yet.
    let dir = TempDir::new()?;
    let parent = dir.path().join("sagemcom");
    let path = parent.join("daemon.toml");
    let config = DaemonConfig::default();

    // Act
    persist(&path, &config)?;

    // Assert — the parent is private and the file re-parses.
    assert_eq!(fs::metadata(&parent)?.permissions().mode() & 0o077, 0);
    assert_eq!(load_config(&path)?.config, config);
    Ok(())
}

#[test]
fn test_config_put_writes_atomically_and_keeps_the_canonical_template() -> Result<(), Box<dyn Error>>
{
    // Arrange — a configuration whose values differ from the defaults.
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    let mut config = DaemonConfig::default();
    config.daemon.interval_secs = 30;
    config.modem.host = "192.168.1.1".to_owned();

    // Act
    persist(&path, &config)?;
    let text = fs::read_to_string(&path)?;

    // Assert — the canonical commented template is the file, mode 0644.
    assert_eq!(text, template(&config));
    assert!(text.starts_with("# sagemcom-daemon configuration."));
    assert!(text.contains("interval_secs = 30"));
    assert!(text.contains("host = \"192.168.1.1\""));
    assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o644);

    // Assert — no temporary file was left behind.
    let leftovers = fs::read_dir(dir.path())?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp"))
        .count();
    assert_eq!(leftovers, 0, "a temporary file was left behind");
    Ok(())
}

#[test]
fn test_config_put_output_reparses() -> Result<(), Box<dyn Error>> {
    // Arrange — a validated configuration and a target path.
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    let mut config = valid_config(dir.path());
    config.daemon.interval_secs = 30;

    // Act
    persist(&path, &config)?;
    let loaded = load_config(&path)?;

    // Assert — the written template parses back to the same configuration.
    assert!(!loaded.used_defaults);
    assert_eq!(loaded.config, config);
    Ok(())
}

#[test]
fn test_config_patch_each_field_moves_only_itself() -> Result<(), Box<dyn Error>> {
    // Arrange — one expected configuration per patchable field.
    let dir = TempDir::new()?;
    let current = valid_config(dir.path());
    let interface = if cfg!(target_os = "macos") {
        "lo0"
    } else {
        "lo"
    };
    let mut interval = current.clone();
    interval.daemon.interval_secs = 30;
    let mut timeout = current.clone();
    timeout.daemon.probe_timeout_secs = 7;
    let mut threshold = current.clone();
    threshold.daemon.failure_threshold = 3;
    let mut cooldown = current.clone();
    cooldown.daemon.reboot_cooldown_secs = 60;
    let mut cap = current.clone();
    cap.daemon.max_reboots_per_run = 4;
    let mut sched = current.clone();
    sched.daemon.scheduled_reboot_secs = 3600;
    let mut named_interface = current.clone();
    interface.clone_into(&mut named_interface.daemon.interface);
    let mut host = current.clone();
    "192.168.1.2".clone_into(&mut host.modem.host);
    let mut port = current.clone();
    port.modem.port = 8080;
    let mut user = current.clone();
    "operator".clone_into(&mut user.modem.user);
    let mut sites = current.clone();
    sites.probes.sites = vec!["https://example.com".to_owned()];
    let cases = [
        (json!({"daemon": {"interval_secs": 30}}), interval),
        (json!({"daemon": {"probe_timeout_secs": 7}}), timeout),
        (json!({"daemon": {"failure_threshold": 3}}), threshold),
        (json!({"daemon": {"reboot_cooldown_secs": 60}}), cooldown),
        (json!({"daemon": {"max_reboots_per_run": 4}}), cap),
        (json!({"daemon": {"scheduled_reboot_secs": 3600}}), sched),
        (json!({"daemon": {"interface": interface}}), named_interface),
        (json!({"modem": {"host": "192.168.1.2"}}), host),
        (json!({"modem": {"port": 8080}}), port),
        (json!({"modem": {"user": "operator"}}), user),
        (json!({"probes": {"sites": ["https://example.com"]}}), sites),
    ];

    // Act and assert — each patch moves exactly one field.
    for (body, expected) in cases {
        let patch = parse_patch(&body).expect("the patch parses");
        let update = update_from_patch(&current, &patch).expect("the patch is valid");
        assert_eq!(update.config, expected, "body: {body}");
        assert!(!update.restart_required, "body: {body}");
    }
    Ok(())
}

#[test]
fn test_config_persist_replaces_the_inode() -> Result<(), Box<dyn Error>> {
    // Arrange — one persisted file.
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    let config = DaemonConfig::default();
    persist(&path, &config)?;
    let before = fs::metadata(&path)?.ino();

    // Act — persist again.
    persist(&path, &config)?;

    // Assert — the rename put a fresh inode in place instead of rewriting in.
    let after = fs::metadata(&path)?.ino();
    assert_ne!(
        before, after,
        "the second persist must rename a fresh inode"
    );
    Ok(())
}

#[test]
fn test_config_persist_failure_keeps_the_old_file() -> Result<(), Box<dyn Error>> {
    // Arrange — a persisted file and a parent that refuses new entries.
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    let mut config = DaemonConfig::default();
    config.daemon.interval_secs = 30;
    persist(&path, &config)?;
    let before = fs::read(&path)?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500))?;

    // Act — the next write fails on the temporary file.
    let mut changed = config.clone();
    changed.daemon.interval_secs = 45;
    let result = persist(&path, &changed);
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;

    // Assert — the old file is untouched.
    assert!(result.is_err(), "a read-only parent refuses the write");
    assert_eq!(fs::read(&path)?, before);
    Ok(())
}

#[test]
fn test_config_changed_fields_names_each_difference() {
    // Arrange — one update that moves a single field.
    let base = DaemonConfig::default();
    let mut updated = base.clone();
    updated.modem.user = "operator-secret".to_owned();
    updated.daemon.max_reboots_per_run = 3;

    // Act
    let fields = changed_fields(&base, &updated);

    // Assert — the dotted names only, never a value.
    assert_eq!(fields, vec!["daemon.max_reboots_per_run", "modem.user"]);
}

#[test]
fn test_config_changed_fields_identical_is_empty() {
    // Arrange — one configuration compared with itself.
    let base = DaemonConfig::default();

    // Act
    let fields = changed_fields(&base, &base);

    // Assert
    assert_eq!(fields, Vec::<&'static str>::new());
}

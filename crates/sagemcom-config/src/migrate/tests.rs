// SPDX-License-Identifier: MIT

//! Unit tests for the one-file migration from `cli.toml` and `daemon.toml`.

use crate::keys;
use crate::schema::{Config, OutputFormat};

use super::{MigrateError, migrate, parse_env_file};

/// Hold one old `daemon.toml` that names every daemon table.
const OLD_DAEMON: &str = r#"
[daemon]
interval_secs = 30
api_min_interval_ms = 250
probe_timeout_secs = 7
failure_threshold = 4
reboot_cooldown_secs = 900
stuck_modem_cooldown_secs = 3600
max_reboots_per_run = 6
scheduled_reboot_secs = 86400
scheduled_reboot_weekday = ""
scheduled_reboot_time = ""
interface = "auto"

[modem]
host = "10.0.0.1"
port = 8080
user = "root"

[probes]
sites = ["https://example.com"]

[control]
socket_path = "/tmp/sagemcom-migrate.sock"
"#;

/// Hold one old `cli.toml` that names every CLI table.
const OLD_CLI: &str = r#"
[modem]
host = "192.0.2.1"
user = "admin"

[output]
format = "pretty"

[tls]
ca_cert = "/tmp/ca.pem"
insecure = true
"#;

#[test]
fn test_migrate_carries_cli_modem_host() {
    // Arrange
    let cli = "[modem]\nhost = \"192.0.2.1\"\n";

    // Act
    let result = migrate(Some(cli), None, None);

    // Assert
    assert_eq!(
        result
            .as_ref()
            .map(|migration| migration.config.modem.host.clone()),
        Ok("192.0.2.1".to_owned())
    );
    assert!(result.is_ok_and(|migration| migration.carried.contains(&"modem.host".to_owned())));
}

#[test]
fn test_migrate_carries_cli_modem_user() {
    // Arrange
    let cli = "[modem]\nuser = \"admin\"\n";

    // Act
    let result = migrate(Some(cli), None, None);

    // Assert
    assert_eq!(
        result
            .as_ref()
            .map(|migration| migration.config.modem.user.clone()),
        Ok("admin".to_owned())
    );
    assert!(result.is_ok_and(|migration| migration.carried.contains(&"modem.user".to_owned())));
}

#[test]
fn test_migrate_carries_cli_output_format() {
    // Arrange
    let cli = "[output]\nformat = \"pretty\"\n";

    // Act
    let result = migrate(Some(cli), None, None);

    // Assert
    assert_eq!(
        result.map(|migration| migration.config.output.format),
        Ok(OutputFormat::Pretty)
    );
}

#[test]
fn test_migrate_carries_cli_tls_ca_cert() {
    // Arrange
    let cli = "[tls]\nca_cert = \"/tmp/ca.pem\"\n";

    // Act
    let result = migrate(Some(cli), None, None);

    // Assert
    assert_eq!(
        result.map(|migration| migration.config.connection.ca_cert),
        Ok("/tmp/ca.pem".to_owned())
    );
}

#[test]
fn test_migrate_inverts_tls_insecure_to_verify_tls_false() {
    // Arrange
    let cli = "[tls]\ninsecure = true\n";

    // Act
    let result = migrate(Some(cli), None, None);

    // Assert
    assert_eq!(
        result.map(|migration| migration.config.connection.verify_tls),
        Ok(false)
    );
}

#[test]
fn test_migrate_secure_tls_keeps_verify_tls_true() {
    // Arrange
    let cli = "[tls]\ninsecure = false\n";

    // Act
    let result = migrate(Some(cli), None, None);

    // Assert
    assert_eq!(
        result.map(|migration| migration.config.connection.verify_tls),
        Ok(true)
    );
}

#[test]
fn test_migrate_maps_every_daemon_table() {
    // Arrange
    let daemon = OLD_DAEMON;

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    let migration = result.ok();
    let config = migration.as_ref().map(|migration| &migration.config);
    assert_eq!(
        config.map(|config| (
            config.daemon.interval_secs,
            config.connection.min_request_interval_ms,
            config.daemon.probe_timeout_secs,
            config.daemon.failure_threshold,
            config.daemon.reboot_cooldown_secs,
            config.daemon.stuck_modem_cooldown_secs,
            config.daemon.max_reboots_per_run,
            config.daemon.scheduled_reboot_secs,
        )),
        Some((30, 250, 7, 4, 900, 3600, 6, 86_400))
    );
    assert_eq!(
        config.map(|config| (
            config.daemon.interface.clone(),
            config.modem.host.clone(),
            config.modem.port,
            config.modem.user.clone(),
            config.probes.sites.clone(),
            config.control.socket_path.clone(),
        )),
        Some((
            "auto".to_owned(),
            "10.0.0.1".to_owned(),
            8080,
            "root".to_owned(),
            vec!["https://example.com".to_owned()],
            "/tmp/sagemcom-migrate.sock".to_owned(),
        ))
    );
}

#[test]
fn test_migrate_reports_an_unknown_old_key_as_dropped() {
    // Arrange
    let daemon = "[daemon]\ninterval_secs = 30\nlegacy_retry_count = 3\n";

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    assert!(result.is_ok_and(|migration| {
        migration
            .dropped
            .contains(&"daemon.legacy_retry_count".to_owned())
    }));
}

#[test]
fn test_migrate_reports_a_wrongly_typed_old_key_as_dropped() {
    // Arrange
    let daemon = "[daemon]\ninterval_secs = \"thirty\"\n";

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    assert!(result.is_ok_and(|migration| {
        migration
            .dropped
            .contains(&"daemon.interval_secs".to_owned())
    }));
}

#[test]
fn test_migrate_reports_an_out_of_range_port_as_dropped() {
    // Arrange
    let daemon = "[modem]\nport = 70000\n";

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    assert!(result.is_ok_and(|migration| {
        migration.dropped.contains(&"modem.port".to_owned())
            && migration.config.modem.port == Config::default().modem.port
    }));
}

#[test]
fn test_migrate_reports_the_inverted_tls_key_as_carried() {
    // Arrange
    let cli = "[tls]\ninsecure = true\n";

    // Act
    let result = migrate(Some(cli), None, None);

    // Assert
    assert!(result.is_ok_and(|migration| {
        migration
            .carried
            .contains(&"connection.verify_tls".to_owned())
    }));
}

#[test]
fn test_migrate_reports_password_as_added_when_no_source_supplies_it() {
    // Arrange
    let daemon = OLD_DAEMON;

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    assert!(result.is_ok_and(|migration| migration.added.contains(&"modem.password".to_owned())));
}

#[test]
fn test_migrate_carries_the_imported_password() {
    // Arrange
    let daemon = OLD_DAEMON;

    // Act
    let result = migrate(None, Some(daemon), Some("fixture-input"));

    // Assert
    let migration = result.ok();
    assert_eq!(
        migration
            .as_ref()
            .map(|migration| migration.config.modem.password.expose()),
        Some("fixture-input")
    );
    assert!(migration.is_some_and(|migration| {
        migration.carried.contains(&"modem.password".to_owned())
            && !migration.added.contains(&"modem.password".to_owned())
    }));
}

#[test]
fn test_migrate_cli_host_wins_over_the_daemon_host() {
    // Arrange
    let cli = "[modem]\nhost = \"192.0.2.9\"\n";
    let daemon = "[modem]\nhost = \"10.0.0.1\"\n";

    // Act
    let result = migrate(Some(cli), Some(daemon), None);

    // Assert
    assert_eq!(
        result.map(|migration| migration.config.modem.host),
        Ok("192.0.2.9".to_owned())
    );
}

#[test]
fn test_migrate_carries_a_daemon_host_when_cli_has_none() {
    // Arrange
    let daemon = "[modem]\nhost = \"10.0.0.1\"\n";

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    assert_eq!(
        result.map(|migration| migration.config.modem.host),
        Ok("10.0.0.1".to_owned())
    );
}

#[test]
fn test_migrate_without_old_files_lists_every_key_as_added() {
    // Arrange
    let key_count = keys::list(&Config::default()).len();

    // Act
    let result = migrate(None, None, None);

    // Assert
    assert_eq!(
        result.map(|migration| (migration.carried.len(), migration.added.len())),
        Ok((0, key_count))
    );
}

#[test]
fn test_migrate_invalid_cli_toml_names_the_file() {
    // Arrange
    let cli = "this is not toml =";

    // Act
    let result = migrate(Some(cli), None, None);

    // Assert
    assert!(matches!(
        result,
        Err(MigrateError::Syntax {
            file: "cli.toml",
            ..
        })
    ));
}

#[test]
fn test_migrate_invalid_daemon_toml_names_the_file() {
    // Arrange
    let daemon = "this is not toml =";

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    assert!(matches!(
        result,
        Err(MigrateError::Syntax {
            file: "daemon.toml",
            ..
        })
    ));
}

#[test]
fn test_migrate_full_cli_document_carries_every_cli_key() {
    // Arrange
    let cli = OLD_CLI;

    // Act
    let result = migrate(Some(cli), Some(OLD_DAEMON), None);

    // Assert
    assert!(result.is_ok_and(|migration| {
        migration.dropped.is_empty()
            && migration.carried.contains(&"output.format".to_owned())
            && migration.carried.contains(&"connection.ca_cert".to_owned())
            && migration
                .carried
                .contains(&"connection.verify_tls".to_owned())
    }));
}

#[test]
fn test_parse_env_file_reads_the_first_password_name() {
    // Arrange
    let text = "SAGEMCOM_PASSWORD=fixture-input\n";

    // Act
    let password = parse_env_file(text);

    // Assert
    assert_eq!(password, Some("fixture-input".to_owned()));
}

#[test]
fn test_parse_env_file_prefers_sagemcom_over_saltrouter() {
    // Arrange
    let text = "SALTROUTER_PASSWORD=old\nSAGEMCOM_PW=new\n";

    // Act
    let password = parse_env_file(text);

    // Assert
    assert_eq!(password, Some("new".to_owned()));
}

#[test]
fn test_parse_env_file_strips_export_and_quotes() {
    // Arrange
    let text = "export SALTROUTER_PW=\"fixture-input\"\n";

    // Act
    let password = parse_env_file(text);

    // Assert
    assert_eq!(password, Some("fixture-input".to_owned()));
}

#[test]
fn test_parse_env_file_ignores_comments_and_other_keys() {
    // Arrange
    let text = "# SAGEMCOM_PASSWORD=commented\nSAGEMCOM_USER=admin\n";

    // Act
    let password = parse_env_file(text);

    // Assert
    assert_eq!(password, None);
}

#[test]
fn test_parse_env_file_skips_an_empty_value() {
    // Arrange
    let text = "SAGEMCOM_PASSWORD=\nSAGEMCOM_PW=fixture-input\n";

    // Act
    let password = parse_env_file(text);

    // Assert
    assert_eq!(password, Some("fixture-input".to_owned()));
}

#[test]
fn test_migrate_reports_an_unknown_old_section_as_dropped() {
    // Arrange
    let daemon = "[legacy]\nretry_count = 3\n";

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    assert!(
        result.is_ok_and(|migration| {
            migration.dropped.contains(&"legacy.retry_count".to_owned())
        })
    );
}

#[test]
fn test_migrate_reports_a_top_level_old_key_as_dropped() {
    // Arrange
    let daemon = "schema = 1\n";

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    assert!(result.is_ok_and(|migration| migration.dropped.contains(&"schema".to_owned())));
}

#[test]
fn test_migrate_reports_a_wrongly_typed_sites_key_as_dropped() {
    // Arrange
    let daemon = "[probes]\nsites = \"https://example.com\"\n";

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    assert!(
        result.is_ok_and(|migration| { migration.dropped.contains(&"probes.sites".to_owned()) })
    );
}

#[test]
fn test_migrate_reports_a_wrongly_typed_tls_key_as_dropped() {
    // Arrange
    let cli = "[tls]\ninsecure = \"yes\"\n";

    // Act
    let result = migrate(Some(cli), None, None);

    // Assert
    assert!(
        result.is_ok_and(|migration| { migration.dropped.contains(&"tls.insecure".to_owned()) })
    );
}

#[test]
fn test_migrate_reports_an_unknown_output_format_as_dropped() {
    // Arrange
    let cli = "[output]\nformat = \"yaml\"\n";

    // Act
    let result = migrate(Some(cli), None, None);

    // Assert
    assert!(
        result.is_ok_and(|migration| { migration.dropped.contains(&"output.format".to_owned()) })
    );
}

#[test]
fn test_migrate_scalar_document_names_the_file() {
    // Arrange
    let cli = "\"just a string\"\n";

    // Act
    let result = migrate(Some(cli), None, None);

    // Assert
    assert!(matches!(
        result,
        Err(MigrateError::Syntax {
            file: "cli.toml",
            ..
        })
    ));
}

#[test]
fn test_parse_env_file_reads_single_quotes() {
    // Arrange
    let text = "SAGEMCOM_PASSWORD='fixture-input'\n";

    // Act
    let password = parse_env_file(text);

    // Assert
    assert_eq!(password, Some("fixture-input".to_owned()));
}

#[test]
fn test_parse_env_file_keeps_an_unquoted_value() {
    // Arrange
    let text = "SAGEMCOM_PASSWORD=fixture-input\n";

    // Act
    let password = parse_env_file(text);

    // Assert
    assert_eq!(password, Some("fixture-input".to_owned()));
}

#[test]
fn test_migrate_reports_a_wrongly_typed_string_key_as_dropped() {
    // Arrange
    let daemon = "[modem]\nhost = 192\n";

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    assert!(result.is_ok_and(|migration| migration.dropped.contains(&"modem.host".to_owned())));
}

#[test]
fn test_migrate_reports_a_negative_interval_as_dropped() {
    // Arrange
    let daemon = "[daemon]\napi_min_interval_ms = -1\n";

    // Act
    let result = migrate(None, Some(daemon), None);

    // Assert
    assert!(result.is_ok_and(|migration| {
        migration
            .dropped
            .contains(&"daemon.api_min_interval_ms".to_owned())
    }));
}

#[test]
fn test_migrate_treats_an_empty_password_as_absent() {
    // Arrange
    let daemon = OLD_DAEMON;

    // Act
    let result = migrate(None, Some(daemon), Some(""));

    // Assert
    assert!(result.is_ok_and(|migration| migration.added.contains(&"modem.password".to_owned())));
}

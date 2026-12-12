// SPDX-License-Identifier: MIT

//! Unit tests for the configuration schema and its defaults.

use super::{
    Config, ConnectionConfig, ControlConfig, DaemonConfig, LoggingConfig, ModemConfig,
    OutputConfig, OutputFormat, ProbesConfig, Protocol, SCHEMA_VERSION, UnknownOutputFormat,
};
use crate::secret::HiddenString;

#[test]
fn test_schema_modem_defaults_match_the_table() {
    // Act
    let modem = Config::default().modem;

    // Assert
    assert_eq!(
        modem,
        ModemConfig {
            host: String::new(),
            port: 80,
            user: String::new(),
            password: HiddenString::from(""),
            protocol: Protocol::Auto,
        }
    );
}

#[test]
fn test_schema_connection_defaults_match_the_table() {
    // Act
    let connection = Config::default().connection;

    // Assert
    assert_eq!(
        connection,
        ConnectionConfig {
            timeout_secs: 30.0,
            min_request_interval_ms: 500,
            ca_cert: String::new(),
            verify_tls: true,
            saltrouter_compat: false,
        }
    );
}

#[test]
fn test_schema_output_defaults_match_the_table() {
    // Act
    let output = Config::default().output;

    // Assert
    assert_eq!(
        output,
        OutputConfig {
            format: OutputFormat::Json,
        }
    );
}

#[test]
fn test_schema_daemon_defaults_match_the_table() {
    // Act
    let daemon = Config::default().daemon;

    // Assert
    assert_eq!(
        daemon,
        DaemonConfig {
            interval_secs: 60,
            probe_timeout_secs: 5,
            failure_threshold: 5,
            reboot_cooldown_secs: 1800,
            max_reboots_per_run: 12,
            stuck_modem_cooldown_secs: 21_600,
            scheduled_reboot_secs: 0,
            scheduled_reboot_weekday: String::new(),
            scheduled_reboot_time: String::new(),
            schedule_timezone: "system".to_owned(),
            interface: "auto".to_owned(),
            require_local_network_grant: true,
        }
    );
}

#[test]
fn test_schema_probes_defaults_match_the_table() {
    // Act
    let probes = Config::default().probes;

    // Assert
    assert_eq!(
        probes,
        ProbesConfig {
            sites: vec![
                "https://www.google.com/generate_204".to_owned(),
                "https://cloudflare.com/cdn-cgi/trace".to_owned(),
                "https://example.com".to_owned(),
            ],
        }
    );
}

#[test]
fn test_schema_control_defaults_match_the_table() {
    // Act
    let control = Config::default().control;

    // Assert
    assert_eq!(
        control,
        ControlConfig {
            socket_path: String::new(),
        }
    );
}

#[test]
fn test_schema_logging_defaults_match_the_table() {
    // Act
    let logging = Config::default().logging;

    // Assert
    assert_eq!(
        logging,
        LoggingConfig {
            file: String::new(),
            filter: "info".to_owned(),
            max_bytes: 10_485_760,
            max_files: 5,
        }
    );
}

#[test]
fn test_schema_default_modem_credentials_are_empty() {
    // Act
    let config = Config::default();

    // Assert
    assert_eq!(config.modem.host, "");
    assert_eq!(config.modem.user, "");
    assert_eq!(config.modem.password.expose(), "");
}

#[test]
fn test_schema_schema_version_is_one() {
    // Act
    let version = SCHEMA_VERSION;

    // Assert
    assert_eq!(version, 1);
}

#[test]
fn test_schema_output_format_all_lists_the_accepted_spellings() {
    // Act
    let all = OutputFormat::ALL;

    // Assert
    assert_eq!(all, ["json", "pretty", "jsonl", "tsv", "raw"]);
}

#[test]
fn test_schema_output_format_from_str_json() {
    // Act
    let format = "json".parse::<OutputFormat>();

    // Assert
    assert_eq!(format, Ok(OutputFormat::Json));
}

#[test]
fn test_schema_output_format_from_str_pretty() {
    // Act
    let format = "pretty".parse::<OutputFormat>();

    // Assert
    assert_eq!(format, Ok(OutputFormat::Pretty));
}

#[test]
fn test_schema_output_format_from_str_jsonl() {
    // Act
    let format = "jsonl".parse::<OutputFormat>();

    // Assert
    assert_eq!(format, Ok(OutputFormat::Jsonl));
}

#[test]
fn test_schema_output_format_from_str_tsv() {
    // Act
    let format = "tsv".parse::<OutputFormat>();

    // Assert
    assert_eq!(format, Ok(OutputFormat::Tsv));
}

#[test]
fn test_schema_output_format_from_str_raw() {
    // Act
    let format = "raw".parse::<OutputFormat>();

    // Assert
    assert_eq!(format, Ok(OutputFormat::Raw));
}

#[test]
fn test_schema_output_format_from_str_unknown_returns_the_value() {
    // Act
    let format = "xml".parse::<OutputFormat>();

    // Assert
    assert_eq!(
        format,
        Err(UnknownOutputFormat {
            value: "xml".to_owned(),
        })
    );
}

#[test]
fn test_schema_output_format_error_lists_every_spelling() {
    // Arrange
    let error = UnknownOutputFormat {
        value: "xml".to_owned(),
    };

    // Act
    let text = error.to_string();

    // Assert
    assert!(OutputFormat::ALL.iter().all(|name| text.contains(name)));
}

#[test]
fn test_schema_protocol_legacy_spelling() {
    // Act
    let name = Protocol::Legacy.as_str();

    // Assert
    assert_eq!(name, "legacy");
}

#[test]
fn test_schema_protocol_rest_spelling() {
    // Act
    let name = Protocol::Rest.as_str();

    // Assert
    assert_eq!(name, "rest");
}

#[test]
fn test_schema_protocol_auto_spelling() {
    // Act
    let name = Protocol::Auto.as_str();

    // Assert
    assert_eq!(name, "auto");
}

#[test]
fn test_schema_output_format_json_spelling() {
    // Act
    let name = OutputFormat::Json.as_str();

    // Assert
    assert_eq!(name, "json");
}

#[test]
fn test_schema_output_format_pretty_spelling() {
    // Act
    let name = OutputFormat::Pretty.as_str();

    // Assert
    assert_eq!(name, "pretty");
}

#[test]
fn test_schema_output_format_jsonl_spelling() {
    // Act
    let name = OutputFormat::Jsonl.as_str();

    // Assert
    assert_eq!(name, "jsonl");
}

#[test]
fn test_schema_output_format_tsv_spelling() {
    // Act
    let name = OutputFormat::Tsv.as_str();

    // Assert
    assert_eq!(name, "tsv");
}

#[test]
fn test_schema_output_format_raw_spelling() {
    // Act
    let name = OutputFormat::Raw.as_str();

    // Assert
    assert_eq!(name, "raw");
}

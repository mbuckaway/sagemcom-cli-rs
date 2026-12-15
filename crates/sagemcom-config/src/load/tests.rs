// SPDX-License-Identifier: MIT

//! Unit tests for the configuration parser.

use std::error::Error;

use super::{ParseError, parse};
use crate::schema::{ColorMode, ColorName, ColorsConfig, Config, OutputFormat, Protocol};
use crate::template::render;

const FULL: &str = r#"
schema_version = 1

[modem]
host = "modem.example"
port = 8081
user = "ada"
password = "s3cret"
protocol = "rest"

[connection]
timeout_secs = 12.5
min_request_interval_ms = 0
ca_cert = "/etc/ssl/ca.pem"
verify_tls = false
saltrouter_compat = true

[output]
format = "pretty"
color = "always"

[output.colors]
heading = "red"
key = "green"
string = "yellow"
number = "blue"
boolean_true = "magenta"
boolean_false = "cyan"
null = "white"
info = "black"
ok = "brightred"
warn = "brightgreen"
error = "brightyellow"
muted = "brightblue"

[daemon]
interval_secs = 120
probe_timeout_secs = 7
failure_threshold = 9
reboot_cooldown_secs = 0
max_reboots_per_run = 3
stuck_modem_cooldown_secs = 0
scheduled_reboot_secs = 0
scheduled_reboot_weekday = "mon"
scheduled_reboot_time = "03:30"
schedule_timezone = "UTC"
interface = "auto"
require_local_network_grant = false

[probes]
sites = ["https://example.com/one", "https://example.com/two"]

[control]
socket_path = "/run/sagemcom/daemon.sock"

[logging]
file = "/var/log/sagemcom.log"
filter = "debug"
max_bytes = 1024
max_files = 3
"#;

fn with_unknown(template: &str, header: &str) -> String {
    template.replacen(header, &format!("{header}bogus = 1\n"), 1)
}

#[test]
fn test_load_template_parses_to_the_default() {
    // Arrange
    let text = render(&Config::default());

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(result, Ok(Config::default()));
}

#[test]
fn test_load_full_document_parses_all_values() -> Result<(), Box<dyn Error>> {
    // Act
    let config = parse(FULL)?;

    // Assert
    assert_modem_and_connection(&config);
    assert_daemon(&config);
    assert_tail(&config);
    Ok(())
}

fn assert_modem_and_connection(config: &Config) {
    assert_eq!(config.modem.host, "modem.example");
    assert_eq!(config.modem.port, 8081);
    assert_eq!(config.modem.user, "ada");
    assert_eq!(config.modem.password.expose(), "s3cret");
    assert_eq!(config.modem.protocol, Protocol::Rest);
    assert_eq!(config.connection.timeout_secs, 12.5);
    assert_eq!(config.connection.min_request_interval_ms, 0);
    assert_eq!(config.connection.ca_cert, "/etc/ssl/ca.pem");
    assert!(!config.connection.verify_tls);
    assert!(config.connection.saltrouter_compat);
    assert_eq!(config.output.format, OutputFormat::Pretty);
    assert_eq!(config.output.color, ColorMode::Always);
    assert_eq!(
        config.output.colors,
        ColorsConfig {
            heading: ColorName::Red,
            key: ColorName::Green,
            string: ColorName::Yellow,
            number: ColorName::Blue,
            boolean_true: ColorName::Magenta,
            boolean_false: ColorName::Cyan,
            null: ColorName::White,
            info: ColorName::Black,
            ok: ColorName::BrightRed,
            warn: ColorName::BrightGreen,
            error: ColorName::BrightYellow,
            muted: ColorName::BrightBlue,
        }
    );
}

fn assert_daemon(config: &Config) {
    assert_eq!(config.daemon.interval_secs, 120);
    assert_eq!(config.daemon.probe_timeout_secs, 7);
    assert_eq!(config.daemon.failure_threshold, 9);
    assert_eq!(config.daemon.reboot_cooldown_secs, 0);
    assert_eq!(config.daemon.max_reboots_per_run, 3);
    assert_eq!(config.daemon.stuck_modem_cooldown_secs, 0);
    assert_eq!(config.daemon.scheduled_reboot_secs, 0);
    assert_eq!(config.daemon.scheduled_reboot_weekday, "mon");
    assert_eq!(config.daemon.scheduled_reboot_time, "03:30");
    assert_eq!(config.daemon.schedule_timezone, "UTC");
    assert_eq!(config.daemon.interface, "auto");
    assert!(!config.daemon.require_local_network_grant);
}

fn assert_tail(config: &Config) {
    assert_eq!(
        config.probes.sites,
        ["https://example.com/one", "https://example.com/two"]
    );
    assert_eq!(config.control.socket_path, "/run/sagemcom/daemon.sock");
    assert_eq!(config.logging.file, "/var/log/sagemcom.log");
    assert_eq!(config.logging.filter, "debug");
    assert_eq!(config.logging.max_bytes, 1024);
    assert_eq!(config.logging.max_files, 3);
}

#[test]
fn test_load_unknown_modem_field_names_the_section_field() {
    // Arrange
    let text = with_unknown(&render(&Config::default()), "[modem]\n");

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::Field {
            key: "modem.bogus".to_owned(),
            message: "unknown field".to_owned(),
        })
    );
}

#[test]
fn test_load_unknown_connection_field_names_the_section_field() {
    // Arrange
    let text = with_unknown(&render(&Config::default()), "[connection]\n");

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::Field {
            key: "connection.bogus".to_owned(),
            message: "unknown field".to_owned(),
        })
    );
}

#[test]
fn test_load_unknown_output_field_names_the_section_field() {
    // Arrange
    let text = with_unknown(&render(&Config::default()), "[output]\n");

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::Field {
            key: "output.bogus".to_owned(),
            message: "unknown field".to_owned(),
        })
    );
}

#[test]
fn test_load_unknown_daemon_field_names_the_section_field() {
    // Arrange
    let text = with_unknown(&render(&Config::default()), "[daemon]\n");

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::Field {
            key: "daemon.bogus".to_owned(),
            message: "unknown field".to_owned(),
        })
    );
}

#[test]
fn test_load_unknown_probes_field_names_the_section_field() {
    // Arrange
    let text = with_unknown(&render(&Config::default()), "[probes]\n");

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::Field {
            key: "probes.bogus".to_owned(),
            message: "unknown field".to_owned(),
        })
    );
}

#[test]
fn test_load_unknown_control_field_names_the_section_field() {
    // Arrange
    let text = with_unknown(&render(&Config::default()), "[control]\n");

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::Field {
            key: "control.bogus".to_owned(),
            message: "unknown field".to_owned(),
        })
    );
}

#[test]
fn test_load_unknown_logging_field_names_the_section_field() {
    // Arrange
    let text = with_unknown(&render(&Config::default()), "[logging]\n");

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::Field {
            key: "logging.bogus".to_owned(),
            message: "unknown field".to_owned(),
        })
    );
}

#[test]
fn test_load_unknown_top_level_section_returns_unknown_section() {
    // Arrange
    let text = format!("{}[extra]\nx = 1\n", render(&Config::default()));

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::UnknownSection {
            key: "extra".to_owned(),
        })
    );
}

#[test]
fn test_load_schema_version_two_returns_unsupported_version() {
    // Arrange
    let text = render(&Config::default()).replacen("schema_version = 1", "schema_version = 2", 1);

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(result, Err(ParseError::UnsupportedVersion { found: 2 }));
}

#[test]
fn test_load_missing_schema_version_returns_missing_key() {
    // Arrange
    let text = render(&Config::default()).replacen("schema_version = 1\n", "", 1);

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::MissingKey {
            key: "schema_version".to_owned(),
        })
    );
}

#[test]
fn test_load_schema_version_wrong_type_returns_field() {
    // Arrange
    let text =
        render(&Config::default()).replacen("schema_version = 1", "schema_version = \"one\"", 1);

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::Field {
            key: "schema_version".to_owned(),
            message: "expected an integer".to_owned(),
        })
    );
}

#[test]
fn test_load_missing_section_returns_missing_key() {
    // Act
    let result = parse("schema_version = 1\n");

    // Assert
    assert_eq!(
        result,
        Err(ParseError::MissingKey {
            key: "modem".to_owned(),
        })
    );
}

#[test]
fn test_load_section_that_is_not_a_table_returns_field() {
    // Act
    let result = parse("schema_version = 1\nmodem = 1\n");

    // Assert
    assert_eq!(
        result,
        Err(ParseError::Field {
            key: "modem".to_owned(),
            message: "expected a table".to_owned(),
        })
    );
}

#[test]
fn test_load_missing_modem_field_returns_missing_key() {
    // Arrange
    let text = render(&Config::default()).replacen("host = \"\"\n", "", 1);

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::MissingKey {
            key: "modem.host".to_owned(),
        })
    );
}

#[test]
fn test_load_wrong_field_type_names_the_field() {
    // Arrange
    let text = render(&Config::default()).replacen("port = 80", "port = \"abc\"", 1);

    // Act
    let result = parse(&text);

    // Assert
    assert!(matches!(
        result,
        Err(ParseError::Field { key, .. }) if key == "modem.port"
    ));
}

#[test]
fn test_load_unknown_protocol_names_the_field() {
    // Arrange
    let text =
        render(&Config::default()).replacen("protocol = \"auto\"", "protocol = \"bogus\"", 1);

    // Act
    let result = parse(&text);

    // Assert
    assert!(matches!(
        result,
        Err(ParseError::Field { key, .. }) if key == "modem.protocol"
    ));
}

#[test]
fn test_load_malformed_toml_returns_syntax() {
    // Act
    let result = parse("schema_version =");

    // Assert
    assert!(matches!(result, Err(ParseError::Syntax { .. })));
}

fn without_output_colors_table(text: &str) -> String {
    let mut kept = Vec::new();
    let mut in_colors = false;
    for line in text.lines() {
        if line == "[output.colors]" {
            in_colors = true;
        } else if line.starts_with('[') {
            in_colors = false;
        }
        if !in_colors && line != "[output.colors]" {
            kept.push(line);
        }
    }
    kept.join("\n")
}

fn assert_missing_color_uses_default(item: &str, default: ColorName) {
    let line = format!("{item} = \"{}\"\n", default.as_str());
    let text = render(&Config::default()).replacen(&line, "", 1);
    assert_eq!(parse(&text), Ok(Config::default()));
}

#[test]
fn test_load_missing_output_color_uses_default() {
    // Arrange
    let text = render(&Config::default()).replacen("color = \"auto\"\n", "", 1);

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(result, Ok(Config::default()));
}

#[test]
fn test_load_missing_output_colors_table_uses_default() {
    // Arrange
    let text = without_output_colors_table(&render(&Config::default()));

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(result, Ok(Config::default()));
}

#[test]
fn test_load_missing_output_colors_heading_uses_default() {
    assert_missing_color_uses_default("heading", ColorName::BrightCyan);
}

#[test]
fn test_load_missing_output_colors_key_uses_default() {
    assert_missing_color_uses_default("key", ColorName::BrightBlue);
}

#[test]
fn test_load_missing_output_colors_string_uses_default() {
    assert_missing_color_uses_default("string", ColorName::Default);
}

#[test]
fn test_load_missing_output_colors_number_uses_default() {
    assert_missing_color_uses_default("number", ColorName::BrightYellow);
}

#[test]
fn test_load_missing_output_colors_boolean_true_uses_default() {
    assert_missing_color_uses_default("boolean_true", ColorName::BrightGreen);
}

#[test]
fn test_load_missing_output_colors_boolean_false_uses_default() {
    assert_missing_color_uses_default("boolean_false", ColorName::BrightRed);
}

#[test]
fn test_load_missing_output_colors_null_uses_default() {
    assert_missing_color_uses_default("null", ColorName::Grey);
}

#[test]
fn test_load_missing_output_colors_info_uses_default() {
    assert_missing_color_uses_default("info", ColorName::BrightCyan);
}

#[test]
fn test_load_missing_output_colors_ok_uses_default() {
    assert_missing_color_uses_default("ok", ColorName::BrightGreen);
}

#[test]
fn test_load_missing_output_colors_warn_uses_default() {
    assert_missing_color_uses_default("warn", ColorName::BrightYellow);
}

#[test]
fn test_load_missing_output_colors_error_uses_default() {
    assert_missing_color_uses_default("error", ColorName::BrightRed);
}

#[test]
fn test_load_missing_output_colors_muted_uses_default() {
    assert_missing_color_uses_default("muted", ColorName::Grey);
}

#[test]
fn test_load_missing_output_format_still_returns_missing_key() {
    // Arrange
    let text = render(&Config::default()).replacen("format = \"human\"\n", "", 1);

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::MissingKey {
            key: "output.format".to_owned(),
        })
    );
}

#[test]
fn test_load_unknown_output_color_mode_names_the_key() {
    // Arrange
    let text = render(&Config::default()).replacen("color = \"auto\"", "color = \"sometimes\"", 1);

    // Act
    let result = parse(&text);

    // Assert
    assert!(matches!(
        result,
        Err(ParseError::Field { key, .. }) if key == "output.color"
    ));
}

#[test]
fn test_load_unknown_output_color_name_names_the_key() {
    // Arrange
    let text = render(&Config::default()).replacen(
        "heading = \"brightcyan\"",
        "heading = \"chartreuse\"",
        1,
    );

    // Act
    let result = parse(&text);

    // Assert
    assert!(matches!(
        result,
        Err(ParseError::Field { key, .. }) if key == "output.colors.heading"
    ));
}

#[test]
fn test_load_wrong_output_color_type_names_the_key() {
    // Arrange
    let text = render(&Config::default()).replacen("color = \"auto\"", "color = 1", 1);

    // Act
    let result = parse(&text);

    // Assert
    assert!(matches!(
        result,
        Err(ParseError::Field { key, .. }) if key == "output.color"
    ));
}

#[test]
fn test_load_wrong_output_color_item_type_names_the_key() {
    // Arrange
    let text = render(&Config::default()).replacen("heading = \"brightcyan\"", "heading = 1", 1);

    // Act
    let result = parse(&text);

    // Assert
    assert!(matches!(
        result,
        Err(ParseError::Field { key, .. }) if key == "output.colors.heading"
    ));
}

#[test]
fn test_load_unknown_output_colors_field_names_the_section_field() {
    // Arrange
    let text = with_unknown(&render(&Config::default()), "[output.colors]\n");

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::Field {
            key: "output.colors.bogus".to_owned(),
            message: "unknown field".to_owned(),
        })
    );
}

#[test]
fn test_load_output_colors_not_a_table_returns_field() {
    // Arrange
    let text = without_output_colors_table(&render(&Config::default())).replacen(
        "color = \"auto\"\n",
        "color = \"auto\"\ncolors = \"red\"\n",
        1,
    );

    // Act
    let result = parse(&text);

    // Assert
    assert_eq!(
        result,
        Err(ParseError::Field {
            key: "output.colors".to_owned(),
            message: "expected a table".to_owned(),
        })
    );
}

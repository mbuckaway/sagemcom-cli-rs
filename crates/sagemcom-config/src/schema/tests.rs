// SPDX-License-Identifier: MIT

//! Unit tests for the configuration schema and its defaults.

use super::{
    ColorMode, ColorName, ColorsConfig, Config, ConnectionConfig, ControlConfig, DaemonConfig,
    LoggingConfig, ModemConfig, OutputConfig, OutputFile, OutputFormat, ProbesConfig, Protocol,
    SCHEMA_VERSION, UnknownColorMode, UnknownColorName, UnknownOutputFormat,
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
            format: OutputFormat::Human,
            color: ColorMode::Auto,
            colors: ColorsConfig::default(),
        }
    );
}

#[test]
fn test_schema_colors_defaults_match_the_table() {
    // Act
    let colors = ColorsConfig::default();

    // Assert
    assert_eq!(
        colors,
        ColorsConfig {
            heading: ColorName::BrightCyan,
            key: ColorName::BrightBlue,
            string: ColorName::Default,
            number: ColorName::BrightYellow,
            boolean_true: ColorName::BrightGreen,
            boolean_false: ColorName::BrightRed,
            null: ColorName::Grey,
            info: ColorName::BrightCyan,
            ok: ColorName::BrightGreen,
            warn: ColorName::BrightYellow,
            error: ColorName::BrightRed,
            muted: ColorName::Grey,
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
    assert_eq!(all, ["human", "json", "pretty", "jsonl", "tsv", "raw"]);
}

#[test]
fn test_schema_output_format_default_is_human() {
    // Act
    let format = OutputFormat::default();

    // Assert
    assert_eq!(format, OutputFormat::Human);
}

#[test]
fn test_schema_output_format_from_str_human() {
    // Act
    let format = "human".parse::<OutputFormat>();

    // Assert
    assert_eq!(format, Ok(OutputFormat::Human));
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
    assert_eq!(
        text,
        "unknown output format `xml`; expected one of human, json, pretty, jsonl, tsv, raw"
    );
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

#[test]
fn test_schema_output_format_human_spelling() {
    // Act
    let name = OutputFormat::Human.as_str();

    // Assert
    assert_eq!(name, "human");
}

#[test]
fn test_schema_color_mode_default_is_auto() {
    // Act
    let mode = ColorMode::default();

    // Assert
    assert_eq!(mode, ColorMode::Auto);
}

#[test]
fn test_schema_color_mode_all_lists_the_accepted_spellings() {
    // Act
    let all = ColorMode::ALL;

    // Assert
    assert_eq!(all, ["auto", "always", "never"]);
}

#[test]
fn test_schema_color_mode_from_str_accepts_every_spelling() {
    // Arrange
    let cases = [
        ("auto", ColorMode::Auto),
        ("always", ColorMode::Always),
        ("never", ColorMode::Never),
    ];

    // Act
    let parsed = cases.map(|(text, _mode)| text.parse::<ColorMode>());

    // Assert
    assert_eq!(parsed, cases.map(|(_text, mode)| Ok(mode)));
}

#[test]
fn test_schema_color_mode_as_str_matches_every_spelling() {
    // Arrange
    let modes = [ColorMode::Auto, ColorMode::Always, ColorMode::Never];

    // Act
    let names = modes.map(ColorMode::as_str);

    // Assert
    assert_eq!(names, ["auto", "always", "never"]);
}

#[test]
fn test_schema_color_mode_from_str_unknown_returns_the_value() {
    // Act
    let mode = "sometimes".parse::<ColorMode>();

    // Assert
    assert_eq!(
        mode,
        Err(UnknownColorMode {
            value: "sometimes".to_owned(),
        })
    );
}

#[test]
fn test_schema_color_mode_error_lists_every_spelling() {
    // Arrange
    let error = UnknownColorMode {
        value: "sometimes".to_owned(),
    };

    // Act
    let text = error.to_string();

    // Assert
    assert_eq!(
        text,
        "unknown color mode `sometimes`; expected one of auto, always, never"
    );
}

#[test]
fn test_schema_color_name_all_lists_the_accepted_spellings() {
    // Act
    let all = ColorName::ALL;

    // Assert
    assert_eq!(
        all,
        [
            "default",
            "black",
            "red",
            "green",
            "yellow",
            "blue",
            "magenta",
            "cyan",
            "white",
            "brightred",
            "brightgreen",
            "brightyellow",
            "brightblue",
            "brightmagenta",
            "brightcyan",
            "brightwhite",
            "grey",
            "brightblack",
        ]
    );
}

#[test]
fn test_schema_color_name_from_str_accepts_every_spelling() {
    // Arrange
    let cases = [
        ("default", ColorName::Default),
        ("black", ColorName::Black),
        ("red", ColorName::Red),
        ("green", ColorName::Green),
        ("yellow", ColorName::Yellow),
        ("blue", ColorName::Blue),
        ("magenta", ColorName::Magenta),
        ("cyan", ColorName::Cyan),
        ("white", ColorName::White),
        ("brightred", ColorName::BrightRed),
        ("brightgreen", ColorName::BrightGreen),
        ("brightyellow", ColorName::BrightYellow),
        ("brightblue", ColorName::BrightBlue),
        ("brightmagenta", ColorName::BrightMagenta),
        ("brightcyan", ColorName::BrightCyan),
        ("brightwhite", ColorName::BrightWhite),
        ("grey", ColorName::Grey),
        ("brightblack", ColorName::BrightBlack),
    ];

    // Act
    let parsed = cases.map(|(text, _name)| text.parse::<ColorName>());

    // Assert
    assert_eq!(parsed, cases.map(|(_text, name)| Ok(name)));
}

#[test]
fn test_schema_color_name_as_str_matches_every_spelling() {
    // Arrange
    let names = [
        ColorName::Default,
        ColorName::Black,
        ColorName::Red,
        ColorName::Green,
        ColorName::Yellow,
        ColorName::Blue,
        ColorName::Magenta,
        ColorName::Cyan,
        ColorName::White,
        ColorName::BrightRed,
        ColorName::BrightGreen,
        ColorName::BrightYellow,
        ColorName::BrightBlue,
        ColorName::BrightMagenta,
        ColorName::BrightCyan,
        ColorName::BrightWhite,
        ColorName::Grey,
        ColorName::BrightBlack,
    ];

    // Act
    let spellings = names.map(ColorName::as_str);

    // Assert
    assert_eq!(spellings, ColorName::ALL);
}

#[test]
fn test_schema_color_name_from_str_unknown_returns_the_value() {
    // Act
    let name = "chartreuse".parse::<ColorName>();

    // Assert
    assert_eq!(
        name,
        Err(UnknownColorName {
            value: "chartreuse".to_owned(),
        })
    );
}

#[test]
fn test_schema_color_name_error_lists_every_spelling() {
    // Arrange
    let error = UnknownColorName {
        value: "chartreuse".to_owned(),
    };
    let expected = format!(
        "unknown color name `chartreuse`; expected one of {}",
        ColorName::ALL.join(", ")
    );

    // Act
    let text = error.to_string();

    // Assert
    assert_eq!(text, expected);
}

#[test]
fn test_schema_output_file_missing_color_and_colors_use_defaults() {
    // Arrange
    let value = serde_json::json!({"format": "json"});

    // Act
    let file: OutputFile = serde_json::from_value(value).expect("the output file deserializes");

    // Assert
    assert_eq!(file.color, ColorMode::Auto);
    assert_eq!(ColorsConfig::from(file.colors), ColorsConfig::default());
}

#[test]
fn test_schema_output_file_missing_color_item_uses_default() {
    // Arrange
    let value = serde_json::json!({"format": "json", "colors": {"heading": "red"}});

    // Act
    let file: OutputFile = serde_json::from_value(value).expect("the output file deserializes");
    let colors = ColorsConfig::from(file.colors);

    // Assert
    assert_eq!(colors.heading, ColorName::Red);
    assert_eq!(colors.muted, ColorsConfig::default().muted);
}

// SPDX-License-Identifier: MIT

//! Unit tests for the configuration template.

use super::{FILE_NAME, render};
use crate::keys::list;
use crate::load::parse;
use crate::schema::{ColorMode, ColorName, Config, OutputFormat};
use crate::secret::HiddenString;

#[test]
fn test_template_default_round_trips_through_the_loader() {
    // Arrange
    let config = Config::default();

    // Act
    let text = render(&config);

    // Assert
    assert_eq!(parse(&text), Ok(config));
}

#[test]
fn test_template_password_with_quotes_backslashes_and_newline_round_trips() {
    // Arrange
    let mut config = Config::default();
    config.modem.password = HiddenString::from("pa\"ss\\word\nnext");

    // Act
    let text = render(&config);

    // Assert
    assert_eq!(parse(&text), Ok(config));
}

#[test]
fn test_template_contains_no_private_example_address() {
    // Arrange
    let config = Config::default();

    // Act
    let text = render(&config);

    // Assert
    assert!(!text.contains("192.168"));
}

#[test]
fn test_template_lists_every_key_from_the_store() {
    // Arrange
    let config = Config::default();
    let keys = list(&config);

    // Act
    let text = render(&config);

    // Assert
    assert!(keys.iter().all(|(key, _)| {
        key.split_once('.').is_some_and(|(section, rest)| {
            text.contains(&format!("[{section}]"))
                && rest.split('.').all(|field| text.contains(field))
        })
    }));
}

#[test]
fn test_template_starts_with_the_schema_version() {
    // Arrange
    let config = Config::default();

    // Act
    let text = render(&config);

    // Assert
    assert!(text.starts_with("schema_version = 1"));
}

#[test]
fn test_template_renders_every_table_header() {
    // Arrange
    let config = Config::default();
    let headers = [
        "[modem]",
        "[connection]",
        "[output]",
        "[output.colors]",
        "[daemon]",
        "[probes]",
        "[control]",
        "[logging]",
    ];

    // Act
    let text = render(&config);

    // Assert
    assert!(headers.iter().all(|header| text.contains(header)));
}

#[test]
fn test_template_renders_the_timeout_with_a_decimal_point() {
    // Arrange
    let config = Config::default();

    // Act
    let text = render(&config);

    // Assert
    assert!(text.contains("timeout_secs = 30.0"));
}

#[test]
fn test_template_file_name_is_config_toml() {
    // Act
    let name = FILE_NAME;

    // Assert
    assert_eq!(name, "config.toml");
}

#[test]
fn test_template_renders_output_human_and_color_auto() {
    // Arrange
    let config = Config::default();

    // Act
    let text = render(&config);

    // Assert
    assert!(text.contains(
        "[output]\n# Output format: human, json, pretty, jsonl, tsv or raw.\nformat = \"human\"\n# Color mode: auto, always or never.\ncolor = \"auto\"\n"
    ));
}

#[test]
fn test_template_renders_every_output_color_default() {
    // Arrange
    let config = Config::default();
    let expected = [
        "heading = \"brightcyan\"",
        "key = \"brightblue\"",
        "string = \"default\"",
        "number = \"brightyellow\"",
        "boolean_true = \"brightgreen\"",
        "boolean_false = \"brightred\"",
        "null = \"grey\"",
        "info = \"brightcyan\"",
        "ok = \"brightgreen\"",
        "warn = \"brightyellow\"",
        "error = \"brightred\"",
        "muted = \"grey\"",
    ];

    // Act
    let text = render(&config);

    // Assert
    assert!(expected.iter().all(|line| text.contains(line)));
}

#[test]
fn test_template_default_matches_packaging_example() {
    // Arrange
    let expected = include_str!("../../../../packaging/config.toml.example");

    // Act
    let text = render(&Config::default());

    // Assert
    assert_eq!(text, expected);
}

#[test]
fn test_template_round_trips_non_default_colors() {
    // Arrange
    let mut config = Config::default();
    config.output.format = OutputFormat::Json;
    config.output.color = ColorMode::Never;
    config.output.colors.heading = ColorName::Red;
    config.output.colors.muted = ColorName::BrightBlack;

    // Act
    let text = render(&config);

    // Assert
    assert_eq!(parse(&text), Ok(config));
}

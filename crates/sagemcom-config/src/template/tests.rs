// SPDX-License-Identifier: MIT

//! Unit tests for the configuration template.

use super::{FILE_NAME, render};
use crate::keys::list;
use crate::load::parse;
use crate::schema::Config;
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
        key.split_once('.').is_some_and(|(section, field)| {
            text.contains(&format!("[{section}]")) && text.contains(field)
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

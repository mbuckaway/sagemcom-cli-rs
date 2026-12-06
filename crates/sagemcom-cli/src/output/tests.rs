// SPDX-License-Identifier: MIT

use serde_json::{Map, Value, json};

use super::{render_error, render_json, write_stderr, write_stdout};

/// Build an envelope without extra keys.
fn no_extras() -> Map<String, Value> {
    Map::new()
}

#[test]
fn test_out_json_compact_returns_exact_bytes() {
    // Arrange
    let value = json!({"serial": "A1B2", "up": true, "count": 2});

    // Act
    let text = render_json(&value);

    // Assert
    assert_eq!(
        text.as_bytes(),
        b"{\"serial\":\"A1B2\",\"up\":true,\"count\":2}\n"
    );
}

#[test]
fn test_out_json_non_ascii_is_utf8() {
    // Arrange
    let value = json!({"name": "café"});

    // Act
    let text = render_json(&value);

    // Assert
    assert_eq!(text.as_bytes(), b"{\"name\":\"caf\xc3\xa9\"}\n");
}

#[test]
fn test_out_json_preserves_insertion_order() {
    // Arrange
    let value = json!({"z": 1, "a": 2});

    // Act
    let text = render_json(&value);

    // Assert
    assert_eq!(text, "{\"z\":1,\"a\":2}\n");
}

#[test]
fn test_out_error_json_returns_exact_bytes() {
    // Arrange
    let extras = no_extras();

    // Act
    let text = render_error("authentication", "bad password", &extras);

    // Assert
    assert_eq!(
        text.as_bytes(),
        b"{\"error\":{\"type\":\"authentication\",\"message\":\"bad password\"}}\n"
    );
}

#[test]
fn test_out_error_escapes_non_ascii() {
    // Arrange
    let extras = no_extras();

    // Act
    let text = render_error("unknown", "café", &extras);

    // Assert
    assert_eq!(
        text.as_bytes(),
        b"{\"error\":{\"type\":\"unknown\",\"message\":\"caf\\u00e9\"}}\n"
    );
    assert!(text.is_ascii());
}

#[test]
fn test_out_error_escapes_astral_character_as_surrogate_pair() {
    // Arrange
    let extras = no_extras();

    // Act
    let text = render_error("unknown", "😀", &extras);

    // Assert
    assert_eq!(
        text.as_bytes(),
        b"{\"error\":{\"type\":\"unknown\",\"message\":\"\\ud83d\\ude00\"}}\n"
    );
    assert!(text.is_ascii());
}

#[test]
fn test_out_error_appends_extras_after_message() {
    // Arrange
    let mut extras = Map::new();
    extras.insert("code".to_owned(), json!(16_777_236));
    extras.insert("xpath".to_owned(), json!("Device"));

    // Act
    let text = render_error("router", "m", &extras);

    // Assert
    assert_eq!(
        text,
        "{\"error\":{\"type\":\"router\",\"message\":\"m\",\"code\":16777236,\"xpath\":\"Device\"}}\n"
    );
}

#[test]
fn test_out_error_escapes_newline_in_message() {
    // Arrange
    let extras = no_extras();

    // Act
    let text = render_error("usage", "a\nb", &extras);

    // Assert
    assert_eq!(
        text.as_bytes(),
        b"{\"error\":{\"type\":\"usage\",\"message\":\"a\\nb\"}}\n"
    );
    assert_eq!(text.lines().count(), 1);
}

#[test]
fn test_out_write_stdout_writes_exact_bytes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut writer = Vec::new();

    // Act
    write_stdout(&mut writer, "café\n")?;

    // Assert
    assert_eq!(writer, b"caf\xc3\xa9\n");
    Ok(())
}

#[test]
fn test_out_write_stderr_writes_exact_bytes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut writer = Vec::new();
    let text = render_error("unknown", "café", &no_extras());

    // Act
    write_stderr(&mut writer, &text)?;

    // Assert
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"unknown\",\"message\":\"caf\\u00e9\"}}\n"
    );
    Ok(())
}

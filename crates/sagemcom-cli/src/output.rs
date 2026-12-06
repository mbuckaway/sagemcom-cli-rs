// SPDX-License-Identifier: MIT

//! Render the CLI result and error envelopes.
//!
//! A success value becomes compact JSON on stdout plus exactly one trailing
//! newline. The value is written as UTF-8 and a non-ASCII scalar is not
//! escaped, matching `json.dumps(..., ensure_ascii=False)` (`output.py:118`).
//!
//! A failure becomes the compact `{"error":{"type":…,"message":…}}` envelope on
//! stderr plus exactly one trailing newline. Every non-ASCII scalar in the
//! envelope is escaped as `\uXXXX`, and an astral scalar becomes a surrogate
//! pair, matching `json.dumps(..., ensure_ascii=True)` (`output.py:141-142`).
//!
//! Both renderers are pure functions that return a [`String`]. [`write_stdout`]
//! and [`write_stderr`] write the finished text to the stream that the caller
//! passes, so a test reads the exact bytes.

use std::fmt::Write as _;
use std::io::{self, Write};

use serde_json::{Map, Value};

/// Render one value as compact JSON plus one trailing newline.
#[must_use]
pub fn render_json(value: &Value) -> String {
    let mut text = value.to_string();
    text.push('\n');
    text
}

/// Render one error as the ASCII-escaped envelope plus one trailing newline.
///
/// The envelope holds `type` and `message` first, then each key of `extras` in
/// its insertion order.
#[must_use]
pub fn render_error(kind: &str, message: &str, extras: &Map<String, Value>) -> String {
    let mut body = Map::new();
    body.insert("type".to_owned(), Value::String(kind.to_owned()));
    body.insert("message".to_owned(), Value::String(message.to_owned()));
    for (key, value) in extras {
        body.insert(key.clone(), value.clone());
    }
    let mut envelope = Map::new();
    envelope.insert("error".to_owned(), Value::Object(body));
    let mut text = escape_non_ascii_to_unicode(&Value::Object(envelope).to_string());
    text.push('\n');
    text
}

/// Write one rendered text to the stream for standard output.
///
/// # Errors
///
/// Return the I/O error from the write.
pub fn write_stdout(writer: &mut impl Write, text: &str) -> io::Result<()> {
    writer.write_all(text.as_bytes())
}

/// Write one rendered text to the stream for standard error.
///
/// # Errors
///
/// Return the I/O error from the write.
pub fn write_stderr(writer: &mut impl Write, text: &str) -> io::Result<()> {
    writer.write_all(text.as_bytes())
}

/// Escape every non-ASCII scalar of one compact JSON text as `\uXXXX`.
///
/// A valid JSON document holds its structure in ASCII bytes, so a non-ASCII
/// scalar can appear only inside a string literal.
fn escape_non_ascii_to_unicode(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_ascii() {
            escaped.push(character);
            continue;
        }
        push_escaped_character(&mut escaped, character);
    }
    escaped
}

/// Append the ASCII escape of one non-ASCII scalar.
fn push_escaped_character(out: &mut String, character: char) {
    let scalar = u32::from(character);
    if scalar <= 0xFFFF {
        push_hex_unit(out, scalar);
        return;
    }
    let offset = scalar - 0x1_0000;
    push_hex_unit(out, 0xD800 + ((offset >> 10) & 0x3FF));
    push_hex_unit(out, 0xDC00 + (offset & 0x3FF));
}

/// Append one `\uXXXX` escape in the lower-case hexadecimal of `json.dumps`.
fn push_hex_unit(out: &mut String, unit: u32) {
    let _ = write!(out, "\\u{unit:04x}");
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: MIT

//! Render the CLI result and error envelopes.
//!
//! A success value passes through **redact → filter → limit → project →
//! render** (`output.py:130-138`). [`emit`] returns the finished text with one
//! trailing newline, or the empty string when the render is empty, so the
//! caller writes nothing for an empty result.
//!
//! A success value is written as UTF-8 and a non-ASCII scalar is not escaped,
//! matching `json.dumps(..., ensure_ascii=False)` (`output.py:118`).
//!
//! A failure in a machine format becomes the compact
//! `{"error":{"type":…,"message":…}}` envelope on stderr plus exactly one
//! trailing newline. Every non-ASCII scalar in the envelope is escaped as
//! `\uXXXX`, and an astral scalar becomes a surrogate pair, matching
//! `json.dumps(..., ensure_ascii=True)` (`output.py:141-142`). The human format
//! writes `error: <message>` plus indented extras instead.
//!
//! Every renderer is a pure function. [`render`] returns the text or a usage
//! error, and [`write_stdout`] and [`write_stderr`] write the finished text to
//! the stream that the caller passes, so a test reads the exact bytes.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::io::{self, Write};

use serde_json::{Map, Value};

use crate::cli::{CliError, Format};
use human::{HumanRender, HumanView, Palette};

/// Render the human-readable layouts and the ANSI palette.
pub mod human;

/// Set the text that replaces a secret value.
pub(crate) const REDACTED: &str = "***";

/// List the key suffixes that name a secret, lower case.
const SECRET_SUFFIXES: [&str; 7] = [
    "password",
    "passphrase",
    "secret",
    "presharedkey",
    "wepkey",
    "pin",
    "token",
];

/// List the write-only sentinel values that stay readable.
const WRITE_ONLY_VALUES: [&str; 3] = ["", "_XMO_WRITE_ONLY_", "_XMO_UNDEFINED_WRITE_ONLY_"];

/// Select the format and the pipeline stages of one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputOptions {
    /// Set the render format.
    pub format: Format,
    /// Set the dotted fields to keep; an empty list keeps every field.
    pub fields: Vec<String>,
    /// Set the filter conditions, combined with AND.
    pub where_: Vec<Where>,
    /// Set the maximum number of list rows.
    pub limit: Option<usize>,
    /// Set whether redaction is skipped.
    pub show_secrets: bool,
    /// Hold the human renderer view, color flag and palette.
    pub human: HumanRender,
}

/// Select one row filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Where {
    /// Set the dotted path to compare.
    key: String,
    /// Set the comparison to apply.
    op: WhereOp,
    /// Set the value to compare with.
    want: String,
}

/// Select the comparison of one row filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WhereOp {
    /// Compare with `key=val`.
    Equal,
    /// Compare with `key!=val`.
    NotEqual,
    /// Search with `key~substr`.
    Contains,
    /// Compare with `key>n`.
    Greater,
    /// Compare with `key<n`.
    Less,
}

/// Redact, filter, limit, project and render one value.
///
/// # Errors
///
/// Return [`CliError`] when a pipeline stage cannot finish. The current stages
/// are infallible; the result keeps the caller's single error type.
pub fn emit(value: &Value, options: &OutputOptions) -> Result<String, CliError> {
    let redacted = if options.show_secrets {
        Cow::Borrowed(value)
    } else {
        redact_cow(value)
    };
    let filtered = filter_rows_cow(&redacted, &options.where_);
    let limited = limit_rows_cow(&filtered, options.limit);
    let projected = project_fields_cow(&limited, &options.fields);
    let mut text = render_with(&projected, options.format, &options.human)?;
    if !text.is_empty() {
        text.push('\n');
    }
    Ok(text)
}

/// Redact one value, borrowing it when it holds no secret.
fn redact_cow(value: &Value) -> Cow<'_, Value> {
    if contains_secret(value) {
        Cow::Owned(redact(value))
    } else {
        Cow::Borrowed(value)
    }
}

/// Return whether one value holds a key that names a secret.
///
/// The predicate over-approximates: a secret key whose value is a write-only
/// sentinel still forces a copy, which keeps the redaction bytes identical.
fn contains_secret(value: &Value) -> bool {
    match value {
        Value::Object(object) => object
            .iter()
            .any(|(key, value)| is_secret_key(key) || contains_secret(value)),
        Value::Array(items) => items.iter().any(contains_secret),
        _ => false,
    }
}

/// Replace every readable secret string with `"***"` (`output.py:13-21`).
#[must_use]
pub fn redact(value: &Value) -> Value {
    match value {
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(key, value)| {
                    let redacted = if is_secret_key(key) {
                        redact_secret(value)
                    } else {
                        redact(value)
                    };
                    (key.clone(), redacted)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact).collect()),
        other => other.clone(),
    }
}

/// Redact one value found under a secret key.
fn redact_secret(value: &Value) -> Value {
    match value {
        Value::String(text) if !is_write_only(text) => Value::String(REDACTED.to_owned()),
        other => redact(other),
    }
}

/// Return whether one key ends with a secret suffix, ignoring case.
pub(crate) fn is_secret_key(key: &str) -> bool {
    let lower = key.to_lowercase();
    SECRET_SUFFIXES.iter().any(|suffix| lower.ends_with(suffix))
}

/// Return whether one string is a write-only sentinel that stays readable.
pub(crate) fn is_write_only(value: &str) -> bool {
    WRITE_ONLY_VALUES.contains(&value)
}

/// Parse the repeatable `--where` expressions.
///
/// # Errors
///
/// Return [`CliError::Usage`] when an expression has no supported operator or
/// an empty or malformed key.
pub fn parse_where(expressions: &[String]) -> Result<Vec<Where>, CliError> {
    expressions
        .iter()
        .map(|expression| parse_where_expression(expression))
        .collect()
}

/// Parse one `key<op>value` expression.
fn parse_where_expression(expression: &str) -> Result<Where, CliError> {
    let (position, op) =
        find_operator(expression).ok_or_else(|| bad_where_expression(expression))?;
    let key = expression.get(..position).unwrap_or_default();
    if key.is_empty() || !key.chars().all(is_key_char) {
        return Err(bad_where_expression(expression));
    }
    let want = expression
        .get(position + op.length()..)
        .unwrap_or_default()
        .to_owned();
    Ok(Where {
        key: key.to_owned(),
        op,
        want,
    })
}

/// Find the first supported operator in one expression.
fn find_operator(expression: &str) -> Option<(usize, WhereOp)> {
    for (position, character) in expression.char_indices() {
        match character {
            '!' => {
                let next = expression
                    .get(position + 1..)
                    .and_then(|rest| rest.chars().next());
                return (next == Some('=')).then_some((position, WhereOp::NotEqual));
            }
            '~' => return Some((position, WhereOp::Contains)),
            '=' => return Some((position, WhereOp::Equal)),
            '>' => return Some((position, WhereOp::Greater)),
            '<' => return Some((position, WhereOp::Less)),
            _ => {}
        }
    }
    None
}

/// Return whether one character can appear in a filter key.
fn is_key_char(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '.' | '@' | '-')
}

/// Build the usage error for one malformed filter expression.
fn bad_where_expression(expression: &str) -> CliError {
    CliError::Usage(format!(
        "bad --where expression `{expression}`; use key=val, key!=val, key~substr, key>n, key<n"
    ))
}

impl WhereOp {
    /// Return the length of the operator text.
    fn length(self) -> usize {
        match self {
            Self::NotEqual => 2,
            Self::Equal | Self::Contains | Self::Greater | Self::Less => 1,
        }
    }
}

/// Keep the list rows that satisfy every condition (`output.py:60-82`).
#[cfg(test)]
fn filter_rows(value: &Value, conditions: &[Where]) -> Value {
    filter_rows_cow(value, conditions).into_owned()
}

/// Keep the list rows that satisfy every condition, borrowing when nothing
/// changes.
fn filter_rows_cow<'a>(value: &'a Value, conditions: &[Where]) -> Cow<'a, Value> {
    if conditions.is_empty() {
        return Cow::Borrowed(value);
    }
    let Value::Array(rows) = value else {
        return Cow::Borrowed(value);
    };
    Cow::Owned(Value::Array(
        rows.iter()
            .filter(|row| {
                conditions
                    .iter()
                    .all(|condition| row_matches(row, condition))
            })
            .cloned()
            .collect(),
    ))
}

/// Return whether one row satisfies one condition.
fn row_matches(row: &Value, condition: &Where) -> bool {
    let found = get_path(row, &condition.key);
    match condition.op {
        WhereOp::Equal => texts_equal(&filter_text(&found), &condition.want),
        WhereOp::NotEqual => !texts_equal(&filter_text(&found), &condition.want),
        WhereOp::Contains => contains_ignore_case(&filter_text(&found), &condition.want),
        WhereOp::Greater => greater_than(&found, &condition.want),
        WhereOp::Less => less_than(&found, &condition.want),
    }
}

/// Return the text that one filter compares.
fn filter_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Compare two texts without regard to case.
fn texts_equal(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

/// Return whether one text holds another, ignoring case.
fn contains_ignore_case(text: &str, wanted: &str) -> bool {
    text.to_lowercase().contains(&wanted.to_lowercase())
}

/// Return whether one value is greater than one numeric text.
fn greater_than(value: &Value, wanted: &str) -> bool {
    number_pair(value, wanted).is_some_and(|(left, right)| left > right)
}

/// Return whether one value is less than one numeric text.
fn less_than(value: &Value, wanted: &str) -> bool {
    number_pair(value, wanted).is_some_and(|(left, right)| left < right)
}

/// Parse both sides of a numeric comparison.
fn number_pair(value: &Value, wanted: &str) -> Option<(f64, f64)> {
    Some((number_of(value)?, wanted.parse().ok()?))
}

/// Return one value as a number when it has a numeric form.
fn number_of(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

/// Keep at most `limit` rows of a list (`output.py:133-134`).
#[cfg(test)]
fn limit_rows(value: &Value, limit: Option<usize>) -> Value {
    limit_rows_cow(value, limit).into_owned()
}

/// Keep at most `limit` rows of a list, borrowing when the limit is absent.
fn limit_rows_cow(value: &Value, limit: Option<usize>) -> Cow<'_, Value> {
    match (value, limit) {
        (Value::Array(rows), Some(limit)) => {
            Cow::Owned(Value::Array(rows.iter().take(limit).cloned().collect()))
        }
        _ => Cow::Borrowed(value),
    }
}

/// Keep the requested fields of each value, borrowing when no field is
/// requested.
fn project_fields_cow<'a>(value: &'a Value, fields: &[String]) -> Cow<'a, Value> {
    if fields.is_empty() {
        Cow::Borrowed(value)
    } else {
        Cow::Owned(project_fields(value, fields))
    }
}

/// Keep the requested fields of each value (`output.py:37-43`).
fn project_fields(value: &Value, fields: &[String]) -> Value {
    if fields.is_empty() {
        return value.clone();
    }
    match value {
        Value::Array(rows) => {
            Value::Array(rows.iter().map(|row| project_fields(row, fields)).collect())
        }
        Value::Object(_) => {
            let mut projected = Map::new();
            for field in fields {
                projected.insert(field.clone(), get_path(value, field));
            }
            Value::Object(projected)
        }
        scalar => scalar.clone(),
    }
}

/// Return the value at one dotted path, or `Null` when it is missing.
fn get_path(value: &Value, path: &str) -> Value {
    let mut current = value;
    for part in path.split('.') {
        match current {
            Value::Object(object) => {
                let Some(next) = object.get(part) else {
                    return Value::Null;
                };
                current = next;
            }
            Value::Array(items) => {
                let Some(index) = list_index(part, items.len()) else {
                    return Value::Null;
                };
                let Some(next) = items.get(index) else {
                    return Value::Null;
                };
                current = next;
            }
            _ => return Value::Null,
        }
    }
    current.clone()
}

/// Resolve one list index, including a negative index from the end.
fn list_index(part: &str, length: usize) -> Option<usize> {
    let digits = part.trim_start_matches('-');
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let index: i64 = part.parse().ok()?;
    let length = i64::try_from(length).ok()?;
    let offset = if index < 0 {
        length.checked_add(index)?
    } else {
        index
    };
    if offset < 0 || offset >= length {
        return None;
    }
    usize::try_from(offset).ok()
}

/// Render one value in one format, without a trailing newline.
///
/// The human format uses the default plain render options.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the pretty serializer cannot encode the
/// value. Every other format always succeeds.
pub fn render(value: &Value, format: Format) -> Result<String, CliError> {
    render_with(value, format, &HumanRender::default())
}

/// Render one value in one format with one set of human render options.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the pretty serializer cannot encode the
/// value. Every other format always succeeds.
pub fn render_with(value: &Value, format: Format, human: &HumanRender) -> Result<String, CliError> {
    match format {
        Format::Human => Ok(human::render_human(value, human)),
        Format::Json => Ok(value.to_string()),
        Format::Pretty => serde_json::to_string_pretty(value)
            .map_err(|error| CliError::Usage(format!("cannot render the value: {error}"))),
        Format::Jsonl => Ok(render_jsonl(value)),
        Format::Tsv => Ok(render_tsv(value)),
        Format::Raw => Ok(render_raw(value)),
    }
}

/// Render one compact JSON row per line (`output.py:99-101`).
fn render_jsonl(value: &Value) -> String {
    match value {
        Value::Array(rows) => rows
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
        row => row.to_string(),
    }
}

/// Render one tab-separated table (`output.py:102-114`).
fn render_tsv(value: &Value) -> String {
    match value {
        Value::Array(rows) if !rows.is_empty() && rows.iter().all(Value::is_object) => {
            let objects: Vec<&Map<String, Value>> =
                rows.iter().filter_map(Value::as_object).collect();
            render_tsv_table(&objects)
        }
        Value::Object(object) => object
            .iter()
            .map(|(key, value)| format!("{key}\t{}", cell(value)))
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Array(items) => items.iter().map(cell).collect::<Vec<_>>().join("\n"),
        scalar => cell(scalar),
    }
}

/// Render one table of objects with the union of their keys as the header.
fn render_tsv_table(rows: &[&Map<String, Value>]) -> String {
    let columns = tsv_columns(rows);
    let mut lines = Vec::with_capacity(rows.len() + 1);
    lines.push(columns.join("\t"));
    for row in rows {
        let cells: Vec<String> = columns
            .iter()
            .map(|column| row.get(column.as_str()).map_or_else(String::new, cell))
            .collect();
        lines.push(cells.join("\t"));
    }
    lines.join("\n")
}

/// Return the header keys of one table, in first-seen order.
fn tsv_columns(rows: &[&Map<String, Value>]) -> Vec<String> {
    let mut columns = Vec::new();
    for row in rows {
        for key in row.keys() {
            if !columns.contains(key) {
                columns.push(key.clone());
            }
        }
    }
    columns
}

/// Render one tab-separated cell (`output.py:85-92`).
fn cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(true) => "true".to_owned(),
        Value::Bool(false) => "false".to_owned(),
        Value::Object(_) | Value::Array(_) => value.to_string(),
        Value::String(text) => sanitize_cell(text),
        Value::Number(number) => number.to_string(),
    }
}

/// Replace the tab and newline characters of one text cell with a space.
fn sanitize_cell(text: &str) -> String {
    text.replace(['\t', '\n'], " ")
}

/// Render one raw string, or one other value through the cell renderer.
fn render_raw(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => cell(other),
    }
}

/// Hold the style and extra fields for one human error rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorRender {
    /// Hold the extra fields to render below the error line.
    pub extras: Map<String, Value>,
    /// Set whether the renderer writes ANSI color.
    pub color: bool,
    /// Hold the ANSI code of each output role.
    pub palette: Palette,
}

impl Default for ErrorRender {
    fn default() -> Self {
        Self {
            extras: Map::new(),
            color: false,
            palette: Palette::default(),
        }
    }
}

/// Render one error as human-readable text plus one trailing newline.
///
/// The first line is `error: <message>` and the machine error type is not
/// written. Each extra follows in insertion order: a scalar as
/// `  key: value`, and a container as `  key:` with its human rendering
/// indented below.
#[must_use]
pub fn render_error_human(_kind: &str, message: &str, options: &ErrorRender) -> String {
    let mut lines = vec![format!(
        "{} {message}",
        options.palette.style_error(options.color, "error:")
    )];
    for (key, value) in &options.extras {
        let styled_key = options.palette.style_key(options.color, key);
        if is_container(value) {
            lines.push(format!("  {styled_key}:"));
            lines.extend(indented_lines(value, options));
            continue;
        }
        lines.push(format!("  {styled_key}: {}", human::token_text(value)));
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// Return whether one error extra renders as an indented container block.
fn is_container(value: &Value) -> bool {
    matches!(value, Value::Object(_) | Value::Array(_))
}

/// Render one container extra as human lines indented under its key.
fn indented_lines(value: &Value, options: &ErrorRender) -> Vec<String> {
    let rendered = human::render_human(
        value,
        &HumanRender {
            view: HumanView::Generic,
            color: options.color,
            palette: options.palette.clone(),
        },
    );
    rendered.lines().map(|line| format!("    {line}")).collect()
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
pub fn write_stdout(writer: &mut (impl Write + ?Sized), text: &str) -> io::Result<()> {
    writer.write_all(text.as_bytes())
}

/// Write one rendered text to the stream for standard error.
///
/// # Errors
///
/// Return the I/O error from the write.
pub fn write_stderr(writer: &mut (impl Write + ?Sized), text: &str) -> io::Result<()> {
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

// SPDX-License-Identifier: MIT

//! Render the bespoke human views for each command family.
//!
//! Every layout computes each width on plain text and applies ANSI color only
//! when the render options enable it. A `HumanView::Generic` selection or an
//! unexpected JSON shape falls back to the generic renderer.

mod device;
mod meta;
mod net;

use serde_json::{Map, Value};

use super::{HumanRender, HumanView, generic_lines, token_text};

/// Set the muted placeholder for an empty collection.
const NONE_TEXT: &str = "(none)";
/// Set the muted placeholder for a missing scalar field.
const UNKNOWN_TEXT: &str = "unknown";
/// Set the muted placeholder for a missing table cell.
const MISSING_TEXT: &str = "-";
/// Set the separator between table columns.
const COLUMN_GAP: &str = "  ";
/// Set the number of spaces per indentation level.
const INDENT_STEP: usize = 2;

/// Select how one table cell formats its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CellKind {
    /// Style the value by its JSON type.
    Auto,
    /// Style a boolean value.
    Bool,
    /// Style a state string with the ok, warn or error color.
    State,
    /// Format a number of seconds as a human duration.
    Duration,
}

/// Select one table column by JSON key, header and cell kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Column {
    /// Set the JSON key of each row.
    pub(super) key: &'static str,
    /// Set the plain header text.
    pub(super) header: &'static str,
    /// Select how each cell formats its value.
    pub(super) kind: CellKind,
}

impl Column {
    /// Build one automatic-typed column.
    pub(super) const fn text(key: &'static str, header: &'static str) -> Self {
        Self {
            key,
            header,
            kind: CellKind::Auto,
        }
    }

    /// Build one boolean column.
    pub(super) const fn flag(key: &'static str, header: &'static str) -> Self {
        Self {
            key,
            header,
            kind: CellKind::Bool,
        }
    }

    /// Build one state column.
    pub(super) const fn state(key: &'static str, header: &'static str) -> Self {
        Self {
            key,
            header,
            kind: CellKind::State,
        }
    }

    /// Build one duration column.
    pub(super) const fn duration(key: &'static str, header: &'static str) -> Self {
        Self {
            key,
            header,
            kind: CellKind::Duration,
        }
    }
}

/// Hold one view render request.
#[derive(Debug, Clone, Copy)]
pub(super) struct View<'a> {
    /// Hold the render options.
    pub(super) options: &'a HumanRender,
}

/// Dispatch one bespoke view, or fall back to the generic layout.
pub(super) fn render(view: HumanView, value: &Value, options: &HumanRender) -> Vec<String> {
    if let Some(lines) = device::render(view, value, options) {
        return lines;
    }
    if let Some(lines) = net::render(view, value, options) {
        return lines;
    }
    if let Some(lines) = meta::render(view, value, options) {
        return lines;
    }
    generic_lines(value, options)
}

impl<'a> View<'a> {
    /// Build one view request.
    pub(super) const fn new(options: &'a HumanRender) -> Self {
        Self { options }
    }

    /// Return whether ANSI color is enabled.
    const fn color(self) -> bool {
        self.options.color
    }

    /// Style one text with the heading role.
    pub(super) fn heading(self, text: &str) -> String {
        self.options.palette.style_heading(self.color(), text)
    }

    /// Style one text with the key role.
    pub(super) fn key(self, text: &str) -> String {
        self.options.palette.style_key(self.color(), text)
    }

    /// Style one text with the string role.
    pub(super) fn string(self, text: &str) -> String {
        self.options.palette.style_string(self.color(), text)
    }

    /// Style one text with the number role.
    pub(super) fn number(self, text: &str) -> String {
        self.options.palette.style_number(self.color(), text)
    }

    /// Style one text with the true role.
    pub(super) fn boolean_true(self, text: &str) -> String {
        self.options.palette.style_boolean_true(self.color(), text)
    }

    /// Style one text with the false role.
    pub(super) fn boolean_false(self, text: &str) -> String {
        self.options.palette.style_boolean_false(self.color(), text)
    }

    /// Style one text with the null role.
    pub(super) fn null(self, text: &str) -> String {
        self.options.palette.style_null(self.color(), text)
    }

    /// Style one text with the info role.
    pub(super) fn info(self, text: &str) -> String {
        self.options.palette.style_info(self.color(), text)
    }

    /// Style one text with the ok role.
    pub(super) fn ok(self, text: &str) -> String {
        self.options.palette.style_ok(self.color(), text)
    }

    /// Style one text with the warn role.
    pub(super) fn warn(self, text: &str) -> String {
        self.options.palette.style_warn(self.color(), text)
    }

    /// Style one text with the error role.
    pub(super) fn error(self, text: &str) -> String {
        self.options.palette.style_error(self.color(), text)
    }

    /// Style one text with the muted role.
    pub(super) fn muted(self, text: &str) -> String {
        self.options.palette.style_muted(self.color(), text)
    }

    /// Style one state text with the tone that its value names.
    pub(super) fn state(self, text: &str) -> String {
        match state_tone(text) {
            Tone::Ok => self.ok(text),
            Tone::Warn => self.warn(text),
            Tone::Error => self.error(text),
            Tone::Plain => self.string(text),
        }
    }

    /// Render one inline token with the color of its JSON type.
    pub(super) fn token(self, value: &Value) -> String {
        match value {
            Value::String(text) => self.string(text),
            Value::Number(number) => self.number(&number.to_string()),
            Value::Bool(true) => self.boolean_true("true"),
            Value::Bool(false) => self.boolean_false("false"),
            Value::Null => self.null("null"),
            Value::Object(_) | Value::Array(_) => self.string(&value.to_string()),
        }
    }

    /// Render one raw scalar value without JSON quoting.
    pub(super) fn raw_scalar(self, value: &Value) -> String {
        match value {
            Value::String(text) => self.string(text),
            other => self.token(other),
        }
    }

    /// Render the muted placeholder for an empty collection.
    pub(super) fn none(self) -> String {
        self.muted(NONE_TEXT)
    }

    /// Render the muted placeholder for a missing scalar field.
    pub(super) fn unknown(self) -> String {
        self.muted(UNKNOWN_TEXT)
    }

    /// Render the muted placeholder for a missing table cell.
    pub(super) fn missing(self) -> String {
        self.muted(MISSING_TEXT)
    }

    /// Render one field as a token, or the unknown placeholder.
    pub(super) fn field_token(self, value: &Value, key: &str) -> String {
        match value.get(key) {
            None | Some(Value::Null) => self.unknown(),
            Some(field) => self.token(field),
        }
    }

    /// Render one state field, or the unknown placeholder.
    pub(super) fn field_state(self, value: &Value, key: &str) -> String {
        match value.get(key) {
            Some(Value::String(text)) => self.state(text),
            None | Some(Value::Null) => self.unknown(),
            Some(other) => self.token(other),
        }
    }

    /// Render one boolean field, or the unknown placeholder.
    pub(super) fn field_bool(self, value: &Value, key: &str) -> String {
        match value.get(key) {
            Some(Value::Bool(true)) => self.boolean_true("true"),
            Some(Value::Bool(false)) => self.boolean_false("false"),
            None | Some(Value::Null) => self.unknown(),
            Some(other) => self.token(other),
        }
    }

    /// Render one scalar array field joined with commas.
    pub(super) fn field_list(self, value: &Value, key: &str) -> String {
        match value.get(key) {
            Some(Value::Array(items)) if items.is_empty() => self.none(),
            Some(Value::Array(items)) => join_tokens(self, items),
            None | Some(Value::Null) => self.unknown(),
            Some(other) => self.token(other),
        }
    }

    /// Render one duration field, or the unknown placeholder.
    pub(super) fn field_duration(self, value: &Value, key: &str) -> String {
        match value.get(key) {
            Some(Value::Number(number)) => match number.as_i64() {
                Some(seconds) => self.string(&human_duration(seconds)),
                None => self.token(&Value::Number(number.clone())),
            },
            None | Some(Value::Null) => self.unknown(),
            Some(other) => self.token(other),
        }
    }

    /// Render one aligned key/value block.
    pub(super) fn kv(self, rows: &[(&str, String)], indent: usize) -> Vec<String> {
        let width = rows
            .iter()
            .map(|(label, _)| label.chars().count())
            .max()
            .unwrap_or(0);
        let prefix = " ".repeat(indent);
        rows.iter()
            .map(|(label, value)| {
                let padding = width.saturating_sub(label.chars().count()) + 1;
                format!("{prefix}{}:{}{value}", self.key(label), " ".repeat(padding))
            })
            .collect()
    }

    /// Render one section title followed by indented body lines.
    pub(super) fn section(self, title: &str, body: Vec<String>) -> Vec<String> {
        let mut lines = vec![self.heading(title)];
        for line in body {
            lines.push(format!("{}{line}", " ".repeat(INDENT_STEP)));
        }
        lines
    }

    /// Render one table of objects with styled headers and cells.
    pub(super) fn table(self, columns: &[Column], value: &Value) -> Vec<String> {
        let rows = table_rows(value);
        if rows.is_empty() || columns.is_empty() {
            return vec![self.none()];
        }
        let widths = column_widths(columns, &rows);
        let header = columns
            .iter()
            .map(|column| (self.heading(column.header), column.header.chars().count()))
            .collect::<Vec<_>>();
        let mut lines = Vec::with_capacity(rows.len() + 1);
        lines.push(join_row(&header, &widths));
        for row in rows {
            let cells = columns
                .iter()
                .map(|column| self.cell(row.get(column.key), column.kind))
                .collect::<Vec<_>>();
            lines.push(join_row(&cells, &widths));
        }
        lines
    }

    /// Render one table cell as styled text and plain width.
    fn cell(self, value: Option<&Value>, kind: CellKind) -> (String, usize) {
        let Some(value) = value.filter(|value| !value.is_null()) else {
            return (self.missing(), MISSING_TEXT.chars().count());
        };
        match kind {
            CellKind::Bool => self.bool_cell(value),
            CellKind::State => self.state_cell(value),
            CellKind::Duration => self.duration_cell(value),
            CellKind::Auto => self.auto_cell(value),
        }
    }

    /// Render one boolean cell.
    fn bool_cell(self, value: &Value) -> (String, usize) {
        match value {
            Value::Bool(true) => (self.boolean_true("true"), 4),
            Value::Bool(false) => (self.boolean_false("false"), 5),
            other => self.auto_cell(other),
        }
    }

    /// Render one state cell.
    fn state_cell(self, value: &Value) -> (String, usize) {
        match value {
            Value::String(text) => (self.state(text), text.chars().count()),
            other => self.auto_cell(other),
        }
    }

    /// Render one duration cell.
    fn duration_cell(self, value: &Value) -> (String, usize) {
        match value.as_i64() {
            Some(seconds) => {
                let text = human_duration(seconds);
                let width = text.chars().count();
                (self.string(&text), width)
            }
            None => self.auto_cell(value),
        }
    }

    /// Render one value with the style of its JSON type.
    fn auto_cell(self, value: &Value) -> (String, usize) {
        match value {
            Value::String(text) if text.is_empty() => (self.missing(), 1),
            Value::String(text) => (self.string(text), text.chars().count()),
            Value::Number(number) => {
                let text = number.to_string();
                let width = text.chars().count();
                (self.number(&text), width)
            }
            Value::Bool(true) => (self.boolean_true("true"), 4),
            Value::Bool(false) => (self.boolean_false("false"), 5),
            Value::Null => (self.dash_cell(), 1),
            Value::Array(items) => self.array_cell(items),
            Value::Object(_) => {
                let text = value.to_string();
                let width = text.chars().count();
                (self.string(&text), width)
            }
        }
    }

    /// Render one scalar array cell as a comma list.
    fn array_cell(self, items: &[Value]) -> (String, usize) {
        if items.is_empty() {
            return (self.missing(), 1);
        }
        let plain = items.iter().map(token_text).collect::<Vec<_>>().join(", ");
        let styled = items
            .iter()
            .map(|item| self.token(item))
            .collect::<Vec<_>>()
            .join(", ");
        (styled, plain.chars().count())
    }

    /// Render one compact dash cell.
    fn dash_cell(self) -> String {
        self.missing()
    }

    /// Render one object as aligned rows with nested blocks.
    pub(super) fn styled_object(self, value: &Value) -> Vec<String> {
        self.styled_object_at(value, 0)
    }

    /// Render one object at one indentation level.
    fn styled_object_at(self, value: &Value, level: usize) -> Vec<String> {
        let Some(object) = value.as_object() else {
            return vec![format!("{}{}", " ".repeat(level), self.token(value))];
        };
        if object.is_empty() {
            return vec![format!("{}{}", " ".repeat(level), self.none())];
        }
        let width = object
            .keys()
            .map(|key| key.chars().count())
            .max()
            .unwrap_or(0);
        let prefix = " ".repeat(level);
        let mut lines = Vec::with_capacity(object.len());
        for (key, item) in object {
            let styled_key = self.key(key);
            match item {
                Value::Object(inner) if inner.is_empty() => {
                    lines.push(format!("{prefix}{styled_key}: {}", self.none()));
                }
                Value::Object(_) => {
                    lines.push(format!("{prefix}{styled_key}:"));
                    lines.extend(self.styled_object_at(item, level + INDENT_STEP));
                }
                _ => {
                    let rendered = self.styled_scalar_value(key, item);
                    let padding = width.saturating_sub(key.chars().count()) + 1;
                    lines.push(format!(
                        "{prefix}{styled_key}:{}{rendered}",
                        " ".repeat(padding)
                    ));
                }
            }
        }
        lines
    }

    /// Render one scalar or array value of an object block.
    fn styled_scalar_value(self, key: &str, value: &Value) -> String {
        match value {
            Value::String(text) if key == "error" => self.error(text),
            Value::String(text) if is_state_key(key) => self.state(text),
            Value::String(text) => self.string(text),
            Value::Number(number) => self.styled_number(key, number),
            Value::Bool(true) => self.boolean_true("true"),
            Value::Bool(false) => self.boolean_false("false"),
            Value::Null => self.null("null"),
            Value::Array(items) if items.is_empty() => self.none(),
            Value::Array(items) => join_tokens(self, items),
            Value::Object(_) => self.string(&value.to_string()),
        }
    }

    /// Render one number of an object block with field-specific formatting.
    fn styled_number(self, key: &str, number: &serde_json::Number) -> String {
        let duration_key = key == "LeaseTime"
            || key == "LeaseTimeRemaining"
            || key == "uptime_secs"
            || key.ends_with("_s");
        if duration_key && let Some(seconds) = number.as_i64() {
            return self.string(&human_duration(seconds));
        }
        if key.to_ascii_lowercase().contains("bytes")
            && let Some(bytes) = number.as_u64()
        {
            return self.string(&human_bytes(bytes));
        }
        self.number(&number.to_string())
    }
}

/// Select the tone of one state text.
enum Tone {
    /// Style a healthy state with the ok role.
    Ok,
    /// Style a degraded state with the warn role.
    Warn,
    /// Style a failed state with the error role.
    Error,
    /// Style an ordinary value with the string role.
    Plain,
}

/// Return the tone of one state text.
fn state_tone(text: &str) -> Tone {
    let lower = text.to_ascii_lowercase();
    match lower.as_str() {
        "up" | "ok" | "enabled" | "enable" | "active" | "complete" | "reachable" | "operation"
        | "connected" | "no_alarm" | "true" | "present" => Tone::Ok,
        "down" | "disabled" | "skipped" | "unknown" | "warning" | "inactive" | "degraded"
        | "disconnected" | "absent" => Tone::Warn,
        "failed" | "error" | "false" | "fault" | "los" | "lof" | "lol" | "alarm" => Tone::Error,
        other if other.contains("alarm") => Tone::Error,
        _ => Tone::Plain,
    }
}

/// Return whether one object key names a state string.
fn is_state_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower == "status"
        || lower == "alarm"
        || lower == "state"
        || lower.ends_with("status")
        || lower.ends_with("state")
}

/// Format one duration in seconds as a compact human text.
pub(super) fn human_duration(seconds: i64) -> String {
    if seconds <= 0 {
        return "0s".to_owned();
    }
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let secs = seconds % 60;
    if days > 0 {
        return format!("{days}d {hours}h {minutes}m {secs}s");
    }
    if hours > 0 {
        return format!("{hours}h {minutes}m {secs}s");
    }
    if minutes > 0 {
        return format!("{minutes}m {secs}s");
    }
    format!("{secs}s")
}

/// Format one byte count with binary units.
pub(super) fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let value = u128::from(bytes);
    let mut divisor: u128 = 1024;
    let mut unit = 1_usize;
    while unit < 4 {
        let next = divisor.saturating_mul(1024);
        if value < next {
            break;
        }
        divisor = next;
        unit += 1;
    }
    let tenths = (value * 10 + divisor / 2) / divisor;
    let label = UNITS.get(unit).copied().unwrap_or("B");
    format!("{}.{} {label}", tenths / 10, tenths % 10)
}

/// Parse one JSON value as a byte count.
pub(super) fn byte_count(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

/// Join scalar array items with commas and their type colors.
fn join_tokens(view: View<'_>, items: &[Value]) -> String {
    items
        .iter()
        .map(|item| view.token(item))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Return the object rows of one table source.
fn table_rows(value: &Value) -> Vec<&Map<String, Value>> {
    match value {
        Value::Array(items) => items.iter().filter_map(Value::as_object).collect(),
        Value::Object(object) if !object.is_empty() => vec![object],
        _ => Vec::new(),
    }
}

/// Return the plain width of each table column.
fn column_widths(columns: &[Column], rows: &[&Map<String, Value>]) -> Vec<usize> {
    columns
        .iter()
        .map(|column| {
            let header = column.header.chars().count();
            let cells = rows
                .iter()
                .filter_map(|row| row.get(column.key))
                .map(|value| plain_cell_width(value, column.kind))
                .max()
                .unwrap_or(0);
            header.max(cells)
        })
        .collect()
}

/// Return the plain width of one cell before styling.
fn plain_cell_width(value: &Value, kind: CellKind) -> usize {
    if value.is_null() {
        return MISSING_TEXT.chars().count();
    }
    match kind {
        CellKind::Auto => plain_auto_width(value),
        CellKind::Bool => match value.as_bool() {
            Some(true) => 4,
            Some(false) => 5,
            None => plain_auto_width(value),
        },
        CellKind::State => match value.as_str() {
            Some(text) if !text.is_empty() => text.chars().count(),
            Some(_) => MISSING_TEXT.chars().count(),
            None => plain_auto_width(value),
        },
        CellKind::Duration => match value.as_i64() {
            Some(seconds) => human_duration(seconds).chars().count(),
            None => plain_auto_width(value),
        },
    }
}

/// Return the plain width of one automatic-typed cell.
fn plain_auto_width(value: &Value) -> usize {
    match value {
        Value::String(text) if text.is_empty() => MISSING_TEXT.chars().count(),
        Value::String(text) => text.chars().count(),
        Value::Number(number) => number.to_string().chars().count(),
        Value::Bool(true) => 4,
        Value::Bool(false) => 5,
        Value::Null => MISSING_TEXT.chars().count(),
        Value::Array(items) if items.is_empty() => MISSING_TEXT.chars().count(),
        Value::Array(items) => items
            .iter()
            .map(token_text)
            .collect::<Vec<_>>()
            .join(", ")
            .chars()
            .count(),
        Value::Object(_) => value.to_string().chars().count(),
    }
}

/// Join one table row with each cell padded to its plain column width.
fn join_row(cells: &[(String, usize)], widths: &[usize]) -> String {
    cells
        .iter()
        .zip(widths)
        .map(|((text, plain_width), column_width)| {
            let padding = column_width.saturating_sub(*plain_width);
            format!("{text}{}", " ".repeat(padding))
        })
        .collect::<Vec<_>>()
        .join(COLUMN_GAP)
        .trim_end()
        .to_owned()
}

/// Return one field of an optional object.
pub(super) fn field<'a>(object: Option<&'a Map<String, Value>>, key: &str) -> Option<&'a Value> {
    object.and_then(|object| object.get(key))
}

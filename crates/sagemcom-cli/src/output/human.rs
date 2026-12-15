// SPDX-License-Identifier: MIT

//! Render one JSON value as human-readable, optionally colored text.
//!
//! The generic renderer mirrors the JSON shape: scalar values render inline,
//! objects align `key: value` rows, arrays of objects render aligned tables,
//! and arrays of scalars join with commas. Every width is computed on plain
//! text so the layout is identical with and without ANSI color, and color off
//! emits no escape byte. The palette comes only from the configuration crate.

use sagemcom_config::{ColorName, ColorsConfig};
use serde_json::{Map, Value};

/// Set the text that replaces an empty object or array.
const NONE_TEXT: &str = "(none)";
/// Set the number of spaces per nesting level.
const INDENT_STEP: usize = 2;
/// Set the separator between table columns.
const COLUMN_GAP: &str = "  ";

/// Select the layout of one human rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HumanView {
    /// Render the generic key/value and table layout of the JSON shape.
    #[default]
    Generic,
    /// Render the one-shot health summary.
    Status,
    /// Render the device identity and system state.
    Info,
    /// Render the connected-host table.
    Hosts,
    /// Render one host object.
    HostShow,
    /// Render the WAN status, addresses and statistics.
    Wan,
    /// Render the optical module metrics and images.
    Fiber,
    /// Render the LAN address, pool and DHCP state.
    Lan,
    /// Render the DNS resolver settings and forwardings.
    Dns,
    /// Render the clock and NTP state.
    Time,
    /// Render the telephony state.
    Voice,
    /// Render the USB state.
    Usb,
    /// Render the LED power-saving state.
    Leds,
    /// Render the login confirmation line.
    Login,
    /// Render the logout confirmation line.
    Logout,
    /// Render the Wi-Fi network table.
    WifiList,
    /// Render one Wi-Fi network as a single-row table.
    WifiShow,
    /// Render the Wi-Fi radio table.
    WifiRadios,
    /// Render the wireless-client table.
    WifiClients,
    /// Render the band-steering configuration.
    WifiSteering,
    /// Render the MAC-filter mode and address list.
    WifiMacFilter,
    /// Render the advanced radio settings.
    WifiRadioAdvanced,
    /// Render the DHCP lease table.
    DhcpLeases,
    /// Render the DHCP reservation table.
    DhcpReservations,
    /// Render the port-forwarding table.
    Portfw,
    /// Render the DMZ state.
    Dmz,
    /// Render the firewall settings and interface table.
    Firewall,
    /// Render the dynamic DNS clients and services.
    Ddns,
    /// Render the `UPnP` state and mappings.
    Upnp,
    /// Render the ARP table.
    DiagArp,
    /// Render the speed-test results.
    DiagSpeedtestResults,
    /// Render the described leaf blocks.
    Describe,
    /// Render the indented subtree shape.
    Tree,
    /// Render the command table.
    Commands,
    /// Render one scalar value.
    GetScalar,
    /// Render several `XPath` values as aligned rows.
    GetMulti,
    /// Render the account permission lists.
    SystemAccounts,
    /// Render the saved-log confirmation line.
    SystemLogsSaved,
    /// Render the daemon status snapshot.
    DaemonStatus,
    /// Render one check-cycle result.
    DaemonCheck,
    /// Render the daemon configuration.
    DaemonConfig,
    /// Render a daemon reload summary.
    DaemonReload,
    /// Render a daemon reboot result.
    DaemonReboot,
    /// Render a daemon stop result.
    DaemonStop,
    /// Render a successful write result.
    Write,
    /// Render a dry-run preview.
    DryRun,
    /// Render the configuration key list.
    ConfigList,
    /// Render one configuration scalar.
    ConfigScalar,
    /// Render the configuration doctor checklist.
    ConfigDoctor,
    /// Render the resolved configuration path.
    ConfigPath,
    /// Render the configuration init report.
    ConfigInit,
    /// Render one configuration change confirmation.
    ConfigSet,
    /// Render the configuration migration report.
    ConfigMigrate,
}

/// Hold the ANSI SGR code of each output role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    /// Set the code for section titles and table headers.
    heading: &'static str,
    /// Set the code for object keys and field labels.
    key: &'static str,
    /// Set the code for string values.
    string: &'static str,
    /// Set the code for numeric values.
    number: &'static str,
    /// Set the code for true values and on or active indicators.
    boolean_true: &'static str,
    /// Set the code for false values and off or inactive indicators.
    boolean_false: &'static str,
    /// Set the code for null and absent values.
    null: &'static str,
    /// Set the code for informational status lines.
    info: &'static str,
    /// Set the code for success results and write confirmations.
    ok: &'static str,
    /// Set the code for warning lines on stderr.
    warn: &'static str,
    /// Set the code for error lines on stderr and failed states.
    error: &'static str,
    /// Set the code for secondary text, markers and hints.
    muted: &'static str,
}

impl Palette {
    /// Build one palette from one configured set of role colors.
    #[must_use]
    pub fn from_config(colors: &ColorsConfig) -> Self {
        Self {
            heading: ansi_code(colors.heading),
            key: ansi_code(colors.key),
            string: ansi_code(colors.string),
            number: ansi_code(colors.number),
            boolean_true: ansi_code(colors.boolean_true),
            boolean_false: ansi_code(colors.boolean_false),
            null: ansi_code(colors.null),
            info: ansi_code(colors.info),
            ok: ansi_code(colors.ok),
            warn: ansi_code(colors.warn),
            error: ansi_code(colors.error),
            muted: ansi_code(colors.muted),
        }
    }

    /// Wrap one text with the key color when color is on.
    #[must_use]
    pub fn style_key(&self, color: bool, text: &str) -> String {
        wrap_code(self.key, color, text)
    }

    /// Wrap one text with the error color when color is on.
    #[must_use]
    pub fn style_error(&self, color: bool, text: &str) -> String {
        wrap_code(self.error, color, text)
    }

    /// Wrap one text with the warn color when color is on.
    #[must_use]
    pub fn style_warn(&self, color: bool, text: &str) -> String {
        wrap_code(self.warn, color, text)
    }

    /// Wrap one text with the heading color when color is on.
    #[must_use]
    pub fn style_heading(&self, color: bool, text: &str) -> String {
        wrap_code(self.heading, color, text)
    }

    /// Wrap one text with the string color when color is on.
    #[must_use]
    pub fn style_string(&self, color: bool, text: &str) -> String {
        wrap_code(self.string, color, text)
    }

    /// Wrap one text with the number color when color is on.
    #[must_use]
    pub fn style_number(&self, color: bool, text: &str) -> String {
        wrap_code(self.number, color, text)
    }

    /// Wrap one text with the true color when color is on.
    #[must_use]
    pub fn style_boolean_true(&self, color: bool, text: &str) -> String {
        wrap_code(self.boolean_true, color, text)
    }

    /// Wrap one text with the false color when color is on.
    #[must_use]
    pub fn style_boolean_false(&self, color: bool, text: &str) -> String {
        wrap_code(self.boolean_false, color, text)
    }

    /// Wrap one text with the null color when color is on.
    #[must_use]
    pub fn style_null(&self, color: bool, text: &str) -> String {
        wrap_code(self.null, color, text)
    }

    /// Wrap one text with the info color when color is on.
    #[must_use]
    pub fn style_info(&self, color: bool, text: &str) -> String {
        wrap_code(self.info, color, text)
    }

    /// Wrap one text with the ok color when color is on.
    #[must_use]
    pub fn style_ok(&self, color: bool, text: &str) -> String {
        wrap_code(self.ok, color, text)
    }

    /// Wrap one text with the muted color when color is on.
    #[must_use]
    pub fn style_muted(&self, color: bool, text: &str) -> String {
        wrap_code(self.muted, color, text)
    }
}

/// Wrap one text with one ANSI SGR code when color is on and the code is not
/// the empty default.
fn wrap_code(code: &str, color: bool, text: &str) -> String {
    if color && !code.is_empty() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

impl Default for Palette {
    fn default() -> Self {
        Self::from_config(&ColorsConfig::default())
    }
}

/// Select how one value renders as human-readable text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HumanRender {
    /// Select the layout of the rendered value.
    pub view: HumanView,
    /// Set whether the renderer writes ANSI color.
    pub color: bool,
    /// Hold the ANSI code of each output role.
    pub palette: Palette,
}

/// Map one configured color name to its ANSI SGR code.
const fn ansi_code(name: ColorName) -> &'static str {
    match name {
        ColorName::Default => "",
        ColorName::Black => "30",
        ColorName::Red => "31",
        ColorName::Green => "32",
        ColorName::Yellow => "33",
        ColorName::Blue => "34",
        ColorName::Magenta => "35",
        ColorName::Cyan => "36",
        ColorName::White => "37",
        ColorName::BrightRed => "91",
        ColorName::BrightGreen => "92",
        ColorName::BrightYellow => "93",
        ColorName::BrightBlue => "94",
        ColorName::BrightMagenta => "95",
        ColorName::BrightCyan => "96",
        ColorName::BrightWhite => "97",
        ColorName::Grey | ColorName::BrightBlack => "90",
    }
}

/// Render one value as human-readable text without a trailing newline.
#[must_use]
pub fn render_human(value: &Value, options: &HumanRender) -> String {
    if options.view == HumanView::Generic {
        return generic_lines(value, options).join("\n");
    }
    views::render(options.view, value, options).join("\n")
}

/// Render one value with the generic layout.
pub(super) fn generic_lines(value: &Value, options: &HumanRender) -> Vec<String> {
    let renderer = Renderer { options };
    renderer.lines(value, 0)
}

/// Hold one render request.
struct Renderer<'a> {
    /// Hold the options of the request.
    options: &'a HumanRender,
}

impl Renderer<'_> {
    /// Render one value as lines at one indentation level.
    fn lines(&self, value: &Value, level: usize) -> Vec<String> {
        match value {
            Value::Object(object) if object.is_empty() => vec![self.none_line(level)],
            Value::Array(items) if items.is_empty() => vec![self.none_line(level)],
            Value::Object(object) => self.object_lines(object, level),
            Value::Array(items) => self.array_lines(items, level),
            scalar => vec![format!("{}{}", indent(level), self.token(scalar))],
        }
    }

    /// Render one inline token of any JSON type.
    fn token(&self, value: &Value) -> String {
        let palette = &self.options.palette;
        match value {
            Value::String(text) => self.style(palette.string, text),
            Value::Number(number) => self.style(palette.number, &number.to_string()),
            Value::Bool(true) => self.style(palette.boolean_true, "true"),
            Value::Bool(false) => self.style(palette.boolean_false, "false"),
            Value::Null => self.style(palette.null, "null"),
            Value::Object(_) | Value::Array(_) => self.style(palette.string, &value.to_string()),
        }
    }

    /// Render one value inline, naming an empty container with the muted text.
    fn inline(&self, value: &Value) -> String {
        match value {
            Value::Object(object) if object.is_empty() => self.none(),
            Value::Array(items) if items.is_empty() => self.none(),
            other => self.token(other),
        }
    }

    /// Wrap one text with one ANSI code when color is enabled and the code
    /// is not the empty default.
    fn style(&self, code: &str, text: &str) -> String {
        wrap_code(code, self.options.color, text)
    }

    /// Render the muted placeholder for an empty object or array.
    fn none(&self) -> String {
        self.style(self.options.palette.muted, NONE_TEXT)
    }

    /// Render the muted placeholder at one indentation level.
    fn none_line(&self, level: usize) -> String {
        format!("{}{}", indent(level), self.none())
    }

    /// Render one object as aligned rows and indented blocks.
    fn object_lines(&self, object: &Map<String, Value>, level: usize) -> Vec<String> {
        let width = object
            .keys()
            .map(|key| key.chars().count())
            .max()
            .unwrap_or(0);
        let prefix = indent(level);
        let mut lines = Vec::with_capacity(object.len());
        for (key, value) in object {
            let styled_key = self.style(self.options.palette.key, key);
            if is_block(value) {
                lines.push(format!("{prefix}{styled_key}:"));
                lines.extend(self.lines(value, level + INDENT_STEP));
                continue;
            }
            let padding = width.saturating_sub(key.chars().count()) + 1;
            lines.push(format!(
                "{prefix}{styled_key}:{}{}",
                " ".repeat(padding),
                self.inline(value)
            ));
        }
        lines
    }

    /// Render one array as tokens, a table or bullet lines.
    fn array_lines(&self, items: &[Value], level: usize) -> Vec<String> {
        if items.iter().all(is_scalar) {
            let text = items
                .iter()
                .map(|item| self.token(item))
                .collect::<Vec<_>>()
                .join(", ");
            return vec![format!("{}{text}", indent(level))];
        }
        if items.iter().all(Value::is_object) {
            let rows: Vec<&Map<String, Value>> =
                items.iter().filter_map(Value::as_object).collect();
            return self.table_lines(&rows, level);
        }
        items
            .iter()
            .map(|item| format!("{}- {}", indent(level), self.inline(item)))
            .collect()
    }

    /// Render one array of objects as an aligned table with a header row.
    fn table_lines(&self, rows: &[&Map<String, Value>], level: usize) -> Vec<String> {
        let columns = table_columns(rows);
        if columns.is_empty() {
            return vec![self.none_line(level)];
        }
        let widths = table_widths(&columns, rows);
        let prefix = indent(level);
        let header = columns
            .iter()
            .map(|column| {
                (
                    self.style(self.options.palette.heading, column),
                    column.chars().count(),
                )
            })
            .collect::<Vec<_>>();
        let mut lines = Vec::with_capacity(rows.len() + 1);
        lines.push(format!("{prefix}{}", join_row(&header, &widths)));
        for row in rows {
            let cells = columns
                .iter()
                .map(|column| self.table_cell(row.get(column.as_str())))
                .collect::<Vec<_>>();
            lines.push(format!("{prefix}{}", join_row(&cells, &widths)));
        }
        lines
    }

    /// Render one table cell as its styled text and plain width.
    fn table_cell(&self, cell: Option<&Value>) -> (String, usize) {
        let Some(value) = cell else {
            return (String::new(), 0);
        };
        let text = token_text(value);
        let width = text.chars().count();
        let styled = if value.is_object() || value.is_array() {
            self.style(self.options.palette.string, &text)
        } else {
            self.token(value)
        };
        (styled, width)
    }
}

/// Return whether one value renders as an indented block.
fn is_block(value: &Value) -> bool {
    match value {
        Value::Object(object) => !object.is_empty(),
        Value::Array(items) => !items.is_empty(),
        _ => false,
    }
}

/// Return whether one value is a scalar.
fn is_scalar(value: &Value) -> bool {
    !matches!(value, Value::Object(_) | Value::Array(_))
}

/// Return the plain text of one JSON token without styling.
pub(crate) fn token_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(true) => "true".to_owned(),
        Value::Bool(false) => "false".to_owned(),
        Value::Null => "null".to_owned(),
        Value::Object(_) | Value::Array(_) => value.to_string(),
    }
}

/// Return one indentation string for one nesting level.
fn indent(level: usize) -> String {
    " ".repeat(level)
}

/// Return the table columns in first-seen key order.
fn table_columns(rows: &[&Map<String, Value>]) -> Vec<String> {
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

/// Return the plain text width of each table column.
fn table_widths(columns: &[String], rows: &[&Map<String, Value>]) -> Vec<usize> {
    columns
        .iter()
        .map(|column| {
            let header = column.chars().count();
            let cells = rows
                .iter()
                .filter_map(|row| row.get(column.as_str()))
                .map(|value| token_text(value).chars().count())
                .max()
                .unwrap_or(0);
            header.max(cells)
        })
        .collect()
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

mod views;

#[cfg(test)]
mod tests;

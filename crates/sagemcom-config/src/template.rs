// SPDX-License-Identifier: MIT

//! Render the documented configuration template.

use crate::schema::{
    ColorsConfig, Config, ConnectionConfig, ControlConfig, DaemonConfig, LoggingConfig,
    ModemConfig, OutputConfig, ProbesConfig,
};

/// Name each output color item, in template order, with its comment.
const COLOR_ROLES: [(&str, &str); 12] = [
    ("heading", "Section titles and table headers."),
    ("key", "Object keys and field labels."),
    ("string", "String values."),
    ("number", "Numeric values."),
    ("boolean_true", "True values and on/active indicators."),
    ("boolean_false", "False values and off/inactive indicators."),
    ("null", "Null and absent values."),
    ("info", "Informational status lines."),
    ("ok", "Success results, ok checks and write confirmations."),
    ("warn", "Warning lines on stderr."),
    ("error", "Error lines on stderr and failed states."),
    ("muted", "Secondary text, (none) markers and hints."),
];

/// Set the file name of the one configuration file.
pub const FILE_NAME: &str = "config.toml";

/// Render the full configuration document.
///
/// The document lists every key, in the same order as the schema, with a short
/// comment that states the meaning and the accepted range. The parser reads
/// the result back to an equal [`Config`].
#[must_use]
pub fn render(config: &Config) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "schema_version = {}",
        integer(i64::from(config.schema_version))
    ));
    render_modem(&config.modem, &mut lines);
    render_connection(&config.connection, &mut lines);
    render_output(&config.output, &mut lines);
    render_daemon(&config.daemon, &mut lines);
    render_schedule(&config.daemon, &mut lines);
    render_probes(&config.probes, &mut lines);
    render_control(&config.control, &mut lines);
    render_logging(&config.logging, &mut lines);
    lines.push(String::new());
    lines.join("\n")
}

fn render_modem(config: &ModemConfig, lines: &mut Vec<String>) {
    lines.push(String::new());
    lines.push("# Modem connection settings.".to_owned());
    lines.push("[modem]".to_owned());
    lines.push("# Host name or address of the modem (required).".to_owned());
    lines.push(format!("host = {}", text(&config.host)));
    lines.push("# Modem HTTP port (1..=65535).".to_owned());
    lines.push(format!("port = {}", integer(i64::from(config.port))));
    lines.push("# Login user (required).".to_owned());
    lines.push(format!("user = {}", text(&config.user)));
    lines.push("# Login password (required).".to_owned());
    lines.push(format!("password = {}", text(config.password.expose())));
    lines.push("# API protocol: legacy, rest or auto.".to_owned());
    lines.push(format!("protocol = {}", text(config.protocol.as_str())));
}

fn render_connection(config: &ConnectionConfig, lines: &mut Vec<String>) {
    lines.push(String::new());
    lines.push("# Connection timing and TLS settings.".to_owned());
    lines.push("[connection]".to_owned());
    lines.push("# Total request timeout in seconds (> 0).".to_owned());
    lines.push(format!("timeout_secs = {}", float(config.timeout_secs)));
    lines.push("# Minimum milliseconds between API requests (0..=86400000).".to_owned());
    lines.push(format!(
        "min_request_interval_ms = {}",
        unsigned(config.min_request_interval_ms)
    ));
    lines.push("# Extra certificate authority PEM path (empty for none).".to_owned());
    lines.push(format!("ca_cert = {}", text(&config.ca_cert)));
    lines.push("# Verify the TLS certificate.".to_owned());
    lines.push(format!("verify_tls = {}", boolean(config.verify_tls)));
    lines.push("# Use the saltrouter-compatible login.".to_owned());
    lines.push(format!(
        "saltrouter_compat = {}",
        boolean(config.saltrouter_compat)
    ));
}

fn render_output(config: &OutputConfig, lines: &mut Vec<String>) {
    lines.push(String::new());
    lines.push("# Command output settings.".to_owned());
    lines.push("[output]".to_owned());
    lines.push("# Output format: human, json, pretty, jsonl, tsv or raw.".to_owned());
    lines.push(format!("format = {}", text(config.format.as_str())));
    lines.push("# Color mode: auto, always or never.".to_owned());
    lines.push(format!("color = {}", text(config.color.as_str())));
    render_colors(&config.colors, lines);
}

fn render_colors(config: &ColorsConfig, lines: &mut Vec<String>) {
    lines.push(String::new());
    lines.push("# Output colors: ANSI color names, or default for no color.".to_owned());
    lines.push("[output.colors]".to_owned());
    let values = [
        config.heading,
        config.key,
        config.string,
        config.number,
        config.boolean_true,
        config.boolean_false,
        config.null,
        config.info,
        config.ok,
        config.warn,
        config.error,
        config.muted,
    ];
    for ((item, comment), color) in COLOR_ROLES.into_iter().zip(values) {
        lines.push(format!("# {comment}"));
        lines.push(format!("{item} = {}", text(color.as_str())));
    }
}

fn render_daemon(config: &DaemonConfig, lines: &mut Vec<String>) {
    lines.push(String::new());
    lines.push("# Daemon cycle and reboot settings.".to_owned());
    lines.push("[daemon]".to_owned());
    lines.push("# Seconds between probe cycles (1..=86400).".to_owned());
    lines.push(format!("interval_secs = {}", integer(config.interval_secs)));
    lines.push("# Seconds to wait for one probe (> 0).".to_owned());
    lines.push(format!(
        "probe_timeout_secs = {}",
        integer(config.probe_timeout_secs)
    ));
    lines.push("# Consecutive failures before a reboot (> 0).".to_owned());
    lines.push(format!(
        "failure_threshold = {}",
        integer(config.failure_threshold)
    ));
    lines.push("# Seconds between reboots (>= 0).".to_owned());
    lines.push(format!(
        "reboot_cooldown_secs = {}",
        integer(config.reboot_cooldown_secs)
    ));
    lines.push("# Most reboots in one daemon run (> 0).".to_owned());
    lines.push(format!(
        "max_reboots_per_run = {}",
        integer(config.max_reboots_per_run)
    ));
    lines.push("# Seconds to quarantine a stuck modem (0..=2592000).".to_owned());
    lines.push(format!(
        "stuck_modem_cooldown_secs = {}",
        integer(config.stuck_modem_cooldown_secs)
    ));
}

fn render_schedule(config: &DaemonConfig, lines: &mut Vec<String>) {
    lines.push("# Repeat reboot interval in seconds (0..=2592000).".to_owned());
    lines.push(format!(
        "scheduled_reboot_secs = {}",
        integer(config.scheduled_reboot_secs)
    ));
    lines.push("# Weekly reboot weekday (empty disables).".to_owned());
    lines.push(format!(
        "scheduled_reboot_weekday = {}",
        text(&config.scheduled_reboot_weekday)
    ));
    lines.push("# Weekly reboot time as HH:MM (empty disables).".to_owned());
    lines.push(format!(
        "scheduled_reboot_time = {}",
        text(&config.scheduled_reboot_time)
    ));
    lines.push("# Time zone for the weekly schedule, or system.".to_owned());
    lines.push(format!(
        "schedule_timezone = {}",
        text(&config.schedule_timezone)
    ));
    lines.push("# Network interface to watch, or auto.".to_owned());
    lines.push(format!("interface = {}", text(&config.interface)));
    lines.push("# Require the local network grant before a reboot.".to_owned());
    lines.push(format!(
        "require_local_network_grant = {}",
        boolean(config.require_local_network_grant)
    ));
}

fn render_probes(config: &ProbesConfig, lines: &mut Vec<String>) {
    lines.push(String::new());
    lines.push("# Connectivity probe targets.".to_owned());
    lines.push("[probes]".to_owned());
    lines.push("# One to 16 absolute http or https URLs.".to_owned());
    lines.push(format!("sites = {}", strings(&config.sites)));
}

fn render_control(config: &ControlConfig, lines: &mut Vec<String>) {
    lines.push(String::new());
    lines.push("# Local control plane settings.".to_owned());
    lines.push("[control]".to_owned());
    lines.push("# Unix socket path (empty for the platform default).".to_owned());
    lines.push(format!("socket_path = {}", text(&config.socket_path)));
}

fn render_logging(config: &LoggingConfig, lines: &mut Vec<String>) {
    lines.push(String::new());
    lines.push("# Daemon log settings.".to_owned());
    lines.push("[logging]".to_owned());
    lines.push("# Log file path (empty for the platform default).".to_owned());
    lines.push(format!("file = {}", text(&config.file)));
    lines.push("# Log filter (non-empty).".to_owned());
    lines.push(format!("filter = {}", text(&config.filter)));
    lines.push("# Rotate the log after this many bytes (> 0).".to_owned());
    lines.push(format!("max_bytes = {}", unsigned(config.max_bytes)));
    lines.push("# Keep this many rotated files (1..=100).".to_owned());
    lines.push(format!("max_files = {}", unsigned(config.max_files)));
}

fn text(value: &str) -> String {
    toml::Value::String(value.to_owned()).to_string()
}

fn integer(value: i64) -> String {
    toml::Value::Integer(value).to_string()
}

fn unsigned(value: u64) -> String {
    value.to_string()
}

fn float(value: f64) -> String {
    toml::Value::Float(value).to_string()
}

fn boolean(value: bool) -> String {
    toml::Value::Boolean(value).to_string()
}

fn strings(values: &[String]) -> String {
    let array = values
        .iter()
        .map(|value| toml::Value::String(value.clone()))
        .collect::<Vec<_>>();
    toml::Value::Array(array).to_string()
}

#[cfg(test)]
mod tests;

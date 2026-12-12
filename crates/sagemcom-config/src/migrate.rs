// SPDX-License-Identifier: MIT

//! Migrate the old `cli.toml` and `daemon.toml` onto the one configuration.
//!
//! The old files are read as loose tables: a key that the new schema cannot
//! carry is reported, never silently dropped, and a key with the wrong type is
//! reported the same way. The caller writes the result with
//! [`crate::save::write_atomic`]; this module never touches a file.

use std::collections::BTreeSet;
use std::str::FromStr;

use crate::keys;
use crate::schema::{Config, OutputFormat};
use crate::secret::HiddenString;

/// Name the old CLI document.
pub const CLI_FILE: &str = "cli.toml";
/// Name the old daemon document.
pub const DAEMON_FILE: &str = "daemon.toml";
/// Set the dotted key that names the login password.
const PASSWORD_KEY: &str = "modem.password";

/// List the old CLI fields in each section.
const CLI_KNOWN: [(&str, &[&str]); 3] = [
    ("modem", &["host", "user"]),
    ("output", &["format"]),
    ("tls", &["ca_cert", "insecure"]),
];

/// List the old daemon fields in each section.
const DAEMON_KNOWN: [(&str, &[&str]); 4] = [
    (
        "daemon",
        &[
            "interval_secs",
            "api_min_interval_ms",
            "probe_timeout_secs",
            "failure_threshold",
            "reboot_cooldown_secs",
            "stuck_modem_cooldown_secs",
            "max_reboots_per_run",
            "scheduled_reboot_secs",
            "scheduled_reboot_weekday",
            "scheduled_reboot_time",
            "interface",
        ],
    ),
    ("modem", &["host", "port", "user"]),
    ("probes", &["sites"]),
    ("control", &["socket_path"]),
];

/// List the environment names that supply the password, in precedence order.
const ENV_NAMES: [&str; 4] = [
    "SAGEMCOM_PASSWORD",
    "SAGEMCOM_PW",
    "SALTROUTER_PASSWORD",
    "SALTROUTER_PW",
];

/// Hold one migrated configuration and the report of what it carried.
#[derive(Debug, Clone, PartialEq)]
pub struct Migration {
    /// Hold the configuration that the old files supplied.
    pub config: Config,
    /// List the new dotted keys that an old key supplied.
    pub carried: Vec<String>,
    /// List the old dotted keys that the new schema cannot carry.
    pub dropped: Vec<String>,
    /// List the new dotted keys that no old key supplied.
    pub added: Vec<String>,
}

/// Report an old document that is not valid TOML.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MigrateError {
    /// Report an old document that does not parse.
    #[error("invalid {file}: {message}; correct the file or pass --from <dir>")]
    Syntax {
        /// Set the old document name.
        file: &'static str,
        /// Set the parser message.
        message: String,
    },
}

/// Hold the configuration and the report while the old files are read.
struct Builder {
    /// Hold the configuration that the old files supply.
    config: Config,
    /// List the new dotted keys that an old key supplied.
    carried: Vec<String>,
    /// List the old dotted keys that the new schema cannot carry.
    dropped: Vec<String>,
}

impl Builder {
    /// Start from the documented defaults.
    fn new() -> Self {
        Self {
            config: Config::default(),
            carried: Vec::new(),
            dropped: Vec::new(),
        }
    }

    /// Push one carried key when it is not already present.
    fn carry(&mut self, key: &str) {
        if !self.carried.iter().any(|existing| existing == key) {
            self.carried.push(key.to_owned());
        }
    }

    /// Report one old key that the new schema cannot carry.
    fn drop_key(&mut self, key: &str) {
        self.dropped.push(key.to_owned());
    }

    /// Read one string old field from a table.
    ///
    /// The old field name is the last segment of the dotted old key.
    fn take_string(&mut self, table: Option<&toml::Table>, old_key: &str) -> Option<String> {
        let value = table.and_then(|table| table.get(field_name(old_key)))?;
        if let Some(text) = value.as_str() {
            return Some(text.to_owned());
        }
        self.drop_key(old_key);
        None
    }

    /// Read one integer old field from a table.
    fn take_integer(&mut self, table: Option<&toml::Table>, old_key: &str) -> Option<i64> {
        let value = table.and_then(|table| table.get(field_name(old_key)))?;
        if let Some(number) = value.as_integer() {
            return Some(number);
        }
        self.drop_key(old_key);
        None
    }

    /// Read one boolean old field from a table.
    fn take_bool(&mut self, table: Option<&toml::Table>, old_key: &str) -> Option<bool> {
        let value = table.and_then(|table| table.get(field_name(old_key)))?;
        if let Some(flag) = value.as_bool() {
            return Some(flag);
        }
        self.drop_key(old_key);
        None
    }

    /// Read one string-array old field from a table.
    fn take_string_array(
        &mut self,
        table: Option<&toml::Table>,
        old_key: &str,
    ) -> Option<Vec<String>> {
        let value = table.and_then(|table| table.get(field_name(old_key)))?;
        if let Some(items) = value.as_array()
            && let Some(values) = items
                .iter()
                .map(toml::Value::as_str)
                .map(|item| item.map(str::to_owned))
                .collect::<Option<Vec<String>>>()
        {
            return Some(values);
        }
        self.drop_key(old_key);
        None
    }
}

/// Return the last dotted segment of one key.
fn field_name(key: &str) -> &str {
    key.rsplit('.').next().unwrap_or(key)
}

/// Migrate the old documents onto one configuration.
///
/// The daemon document fills every daemon table first, then the CLI document
/// overrides the modem, output and TLS values that both documents can hold. An
/// old key that the new schema cannot carry, and an old key with the wrong
/// type, are reported in [`Migration::dropped`]. A missing document is `None`.
///
/// # Errors
///
/// Return [`MigrateError::Syntax`] when a supplied document is not valid TOML.
pub fn migrate(
    cli: Option<&str>,
    daemon: Option<&str>,
    password: Option<&str>,
) -> Result<Migration, MigrateError> {
    let mut builder = Builder::new();
    if let Some(text) = daemon {
        apply_daemon(text, &mut builder)?;
    }
    if let Some(text) = cli {
        apply_cli(text, &mut builder)?;
    }
    if let Some(password) = password.filter(|value| !value.is_empty()) {
        builder.config.modem.password = HiddenString::from(password);
        builder.carry(PASSWORD_KEY);
    }
    let carried_set: BTreeSet<&str> = builder.carried.iter().map(String::as_str).collect();
    let added = keys::list(&builder.config)
        .into_iter()
        .map(|(key, _value)| key)
        .filter(|key| !carried_set.contains(key.as_str()))
        .collect();
    Ok(Migration {
        config: builder.config,
        carried: builder.carried,
        dropped: builder.dropped,
        added,
    })
}

/// Apply one old CLI document.
fn apply_cli(text: &str, builder: &mut Builder) -> Result<(), MigrateError> {
    let root = parse_old(text, CLI_FILE)?;
    let modem = section(&root, "modem");
    if let Some(host) = builder.take_string(modem, "modem.host") {
        builder.config.modem.host = host;
        builder.carry("modem.host");
    }
    if let Some(user) = builder.take_string(modem, "modem.user") {
        builder.config.modem.user = user;
        builder.carry("modem.user");
    }
    apply_cli_output(section(&root, "output"), builder);
    apply_cli_tls(section(&root, "tls"), builder);
    report_unknown(&root, &CLI_KNOWN, builder);
    Ok(())
}

/// Apply the old `[output]` table.
fn apply_cli_output(table: Option<&toml::Table>, builder: &mut Builder) {
    let Some(format) = builder.take_string(table, "output.format") else {
        return;
    };
    match OutputFormat::from_str(&format) {
        Ok(parsed) => {
            builder.config.output.format = parsed;
            builder.carry("output.format");
        }
        Err(_error) => builder.drop_key("output.format"),
    }
}

/// Apply the old `[tls]` table, inverting `insecure` into `verify_tls`.
fn apply_cli_tls(table: Option<&toml::Table>, builder: &mut Builder) {
    if let Some(ca_cert) = builder.take_string(table, "tls.ca_cert") {
        builder.config.connection.ca_cert = ca_cert;
        builder.carry("connection.ca_cert");
    }
    if let Some(insecure) = builder.take_bool(table, "tls.insecure") {
        builder.config.connection.verify_tls = !insecure;
        builder.carry("connection.verify_tls");
    }
}

/// Apply one old daemon document.
fn apply_daemon(text: &str, builder: &mut Builder) -> Result<(), MigrateError> {
    let root = parse_old(text, DAEMON_FILE)?;
    let values = section(&root, "daemon");
    apply_daemon_timers(values, builder);
    apply_daemon_limits(values, builder);
    apply_daemon_schedule(values, builder);
    apply_daemon_modem(section(&root, "modem"), builder);
    apply_daemon_probes(section(&root, "probes"), builder);
    apply_daemon_control(section(&root, "control"), builder);
    report_unknown(&root, &DAEMON_KNOWN, builder);
    Ok(())
}

/// Apply the old `[daemon]` timers.
fn apply_daemon_timers(table: Option<&toml::Table>, builder: &mut Builder) {
    if let Some(value) = builder.take_integer(table, "daemon.interval_secs") {
        builder.config.daemon.interval_secs = value;
        builder.carry("daemon.interval_secs");
    }
    if let Some(value) = builder.take_integer(table, "daemon.api_min_interval_ms") {
        match u64::try_from(value) {
            Ok(value) => {
                builder.config.connection.min_request_interval_ms = value;
                builder.carry("connection.min_request_interval_ms");
            }
            Err(_error) => builder.drop_key("daemon.api_min_interval_ms"),
        }
    }
    if let Some(value) = builder.take_integer(table, "daemon.probe_timeout_secs") {
        builder.config.daemon.probe_timeout_secs = value;
        builder.carry("daemon.probe_timeout_secs");
    }
    if let Some(value) = builder.take_integer(table, "daemon.failure_threshold") {
        builder.config.daemon.failure_threshold = value;
        builder.carry("daemon.failure_threshold");
    }
}

/// Apply the old `[daemon]` limits and the repeat reboot interval.
fn apply_daemon_limits(table: Option<&toml::Table>, builder: &mut Builder) {
    if let Some(value) = builder.take_integer(table, "daemon.reboot_cooldown_secs") {
        builder.config.daemon.reboot_cooldown_secs = value;
        builder.carry("daemon.reboot_cooldown_secs");
    }
    if let Some(value) = builder.take_integer(table, "daemon.stuck_modem_cooldown_secs") {
        builder.config.daemon.stuck_modem_cooldown_secs = value;
        builder.carry("daemon.stuck_modem_cooldown_secs");
    }
    if let Some(value) = builder.take_integer(table, "daemon.max_reboots_per_run") {
        builder.config.daemon.max_reboots_per_run = value;
        builder.carry("daemon.max_reboots_per_run");
    }
    if let Some(value) = builder.take_integer(table, "daemon.scheduled_reboot_secs") {
        builder.config.daemon.scheduled_reboot_secs = value;
        builder.carry("daemon.scheduled_reboot_secs");
    }
}

/// Apply the old `[daemon]` weekly schedule and the interface.
fn apply_daemon_schedule(table: Option<&toml::Table>, builder: &mut Builder) {
    if let Some(value) = builder.take_string(table, "daemon.scheduled_reboot_weekday") {
        builder.config.daemon.scheduled_reboot_weekday = value;
        builder.carry("daemon.scheduled_reboot_weekday");
    }
    if let Some(value) = builder.take_string(table, "daemon.scheduled_reboot_time") {
        builder.config.daemon.scheduled_reboot_time = value;
        builder.carry("daemon.scheduled_reboot_time");
    }
    if let Some(value) = builder.take_string(table, "daemon.interface") {
        builder.config.daemon.interface = value;
        builder.carry("daemon.interface");
    }
}

/// Apply the old `[modem]` table of the daemon document.
fn apply_daemon_modem(table: Option<&toml::Table>, builder: &mut Builder) {
    if let Some(host) = builder.take_string(table, "modem.host") {
        builder.config.modem.host = host;
        builder.carry("modem.host");
    }
    if let Some(port) = builder.take_integer(table, "modem.port") {
        match u16::try_from(port) {
            Ok(port) => {
                builder.config.modem.port = port;
                builder.carry("modem.port");
            }
            Err(_error) => builder.drop_key("modem.port"),
        }
    }
    if let Some(user) = builder.take_string(table, "modem.user") {
        builder.config.modem.user = user;
        builder.carry("modem.user");
    }
}

/// Apply the old `[probes]` table.
fn apply_daemon_probes(table: Option<&toml::Table>, builder: &mut Builder) {
    if let Some(sites) = builder.take_string_array(table, "probes.sites") {
        builder.config.probes.sites = sites;
        builder.carry("probes.sites");
    }
}

/// Apply the old `[control]` table.
fn apply_daemon_control(table: Option<&toml::Table>, builder: &mut Builder) {
    if let Some(path) = builder.take_string(table, "control.socket_path") {
        builder.config.control.socket_path = path;
        builder.carry("control.socket_path");
    }
}

/// Parse one old document as a loose table.
fn parse_old(text: &str, file: &'static str) -> Result<toml::Table, MigrateError> {
    let value: toml::Value =
        toml::from_str(text).map_err(|error: toml::de::Error| MigrateError::Syntax {
            file,
            message: error.message().to_owned(),
        })?;
    value
        .as_table()
        .cloned()
        .ok_or_else(|| MigrateError::Syntax {
            file,
            message: "the document must be a table".to_owned(),
        })
}

/// Return one section table, or `None` when it is absent.
fn section<'a>(root: &'a toml::Table, name: &str) -> Option<&'a toml::Table> {
    root.get(name).and_then(toml::Value::as_table)
}

/// Report every old key that no mapping names.
fn report_unknown(root: &toml::Table, known: &[(&str, &[&str])], builder: &mut Builder) {
    for (name, value) in root {
        let fields = known
            .iter()
            .find(|(section, _fields)| section == name)
            .map(|(_section, fields)| *fields);
        let Some(table) = value.as_table() else {
            builder.drop_key(name);
            continue;
        };
        let Some(fields) = fields else {
            let unknown: Vec<String> = table
                .keys()
                .map(|field| format!("{name}.{field}"))
                .collect();
            for key in unknown {
                builder.drop_key(&key);
            }
            continue;
        };
        for field in table.keys() {
            if !fields.contains(&field.as_str()) {
                builder.drop_key(&format!("{name}.{field}"));
            }
        }
    }
}

/// Read the password from one environment-file text.
///
/// The four names are tried in precedence order, and an empty value counts as
/// absent. Other keys, comments and a leading `export` are ignored.
#[must_use]
pub fn parse_env_file(text: &str) -> Option<String> {
    let pairs: Vec<(&str, String)> = text.lines().filter_map(parse_env_line).collect();
    ENV_NAMES.iter().find_map(|name| {
        pairs
            .iter()
            .find(|(key, _value)| key == name)
            .map(|(_key, value)| value.clone())
            .filter(|value| !value.is_empty())
    })
}

/// Read one `NAME=value` line.
fn parse_env_line(line: &str) -> Option<(&str, String)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
    let (name, value) = line.split_once('=')?;
    Some((name.trim(), unquote(value.trim())))
}

/// Remove one matching pair of surrounding quotes.
fn unquote(value: &str) -> String {
    let Some(first) = value.chars().next() else {
        return String::new();
    };
    let quoted = matches!(first, '"' | '\'');
    let trimmed = value.strip_prefix(first).unwrap_or(value);
    if quoted && let Some(inner) = trimmed.strip_suffix(first) {
        return inner.to_owned();
    }
    value.to_owned()
}

#[cfg(test)]
mod tests;

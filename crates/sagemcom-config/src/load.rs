// SPDX-License-Identifier: MIT

//! Parse one configuration document and report a precise key on failure.

use serde::de::DeserializeOwned;

use crate::schema::{
    ColorName, ColorsConfig, Config, ConnectionConfig, ControlConfig, DaemonConfig, LoggingConfig,
    ModemConfig, OutputConfig, OutputFormat, ProbesConfig, SCHEMA_VERSION,
};
use crate::secret::HiddenString;

/// Name the seven top-level sections in document order.
const SECTION_NAMES: [&str; 7] = [
    "modem",
    "connection",
    "output",
    "daemon",
    "probes",
    "control",
    "logging",
];

const MODEM_FIELDS: [&str; 5] = ["host", "port", "user", "password", "protocol"];
const CONNECTION_FIELDS: [&str; 5] = [
    "timeout_secs",
    "min_request_interval_ms",
    "ca_cert",
    "verify_tls",
    "saltrouter_compat",
];
const OUTPUT_FIELDS: [&str; 3] = ["format", "color", "colors"];
const COLORS_FIELDS: [&str; 12] = [
    "heading",
    "key",
    "string",
    "number",
    "boolean_true",
    "boolean_false",
    "null",
    "info",
    "ok",
    "warn",
    "error",
    "muted",
];
const DAEMON_FIELDS: [&str; 12] = [
    "interval_secs",
    "probe_timeout_secs",
    "failure_threshold",
    "reboot_cooldown_secs",
    "max_reboots_per_run",
    "stuck_modem_cooldown_secs",
    "scheduled_reboot_secs",
    "scheduled_reboot_weekday",
    "scheduled_reboot_time",
    "schedule_timezone",
    "interface",
    "require_local_network_grant",
];
const PROBES_FIELDS: [&str; 1] = ["sites"];
const CONTROL_FIELDS: [&str; 1] = ["socket_path"];
const LOGGING_FIELDS: [&str; 4] = ["file", "filter", "max_bytes", "max_files"];

/// Report a configuration document that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// Report malformed TOML.
    #[error("invalid TOML: {message}")]
    Syntax {
        /// Set the parser message.
        message: String,
    },
    /// Report a top-level section that the schema does not name.
    #[error("unknown configuration section `{key}`")]
    UnknownSection {
        /// Set the section name.
        key: String,
    },
    /// Report a schema version that this build does not support.
    #[error("unsupported schema_version {found}; this build supports 1")]
    UnsupportedVersion {
        /// Set the version that the document names.
        found: i64,
    },
    /// Report a field that is absent, unknown or wrongly typed.
    #[error("invalid value for `{key}`: {message}")]
    Field {
        /// Set the dotted key.
        key: String,
        /// Set the reason.
        message: String,
    },
    /// Report a key that the document does not hold.
    #[error("missing configuration key `{key}`")]
    MissingKey {
        /// Set the dotted key.
        key: String,
    },
}

/// Parse one configuration document.
///
/// The parser checks the section names and the schema version first, then reads
/// each table in turn and reports a failure as the dotted `section.field` key.
/// The color mode and each color item fall back to the schema default when
/// absent; every other key is required.
///
/// # Errors
///
/// Return [`ParseError`] when the text is not valid TOML, when a section or key
/// is unknown or absent, when a value has the wrong type, or when the schema
/// version is not 1.
pub fn parse(text: &str) -> Result<Config, ParseError> {
    let value: toml::Value =
        toml::from_str(text).map_err(|error: toml::de::Error| ParseError::Syntax {
            message: error.message().to_owned(),
        })?;
    let root = value.as_table().ok_or_else(|| ParseError::Syntax {
        message: "the document must be a table".to_owned(),
    })?;
    check_unknown_sections(root)?;
    let schema_version = parse_schema_version(root)?;
    Ok(Config {
        schema_version,
        modem: parse_modem(root)?,
        connection: parse_connection(root)?,
        output: parse_output(root)?,
        daemon: parse_daemon(root)?,
        probes: parse_probes(root)?,
        control: parse_control(root)?,
        logging: parse_logging(root)?,
    })
}

fn check_unknown_sections(root: &toml::Table) -> Result<(), ParseError> {
    for key in root.keys() {
        if key != "schema_version" && !SECTION_NAMES.contains(&key.as_str()) {
            return Err(ParseError::UnknownSection { key: key.clone() });
        }
    }
    Ok(())
}

fn parse_schema_version(root: &toml::Table) -> Result<u32, ParseError> {
    let value = root
        .get("schema_version")
        .ok_or_else(|| ParseError::MissingKey {
            key: "schema_version".to_owned(),
        })?;
    let found = value.as_integer().ok_or_else(|| ParseError::Field {
        key: "schema_version".to_owned(),
        message: "expected an integer".to_owned(),
    })?;
    if found == i64::from(SCHEMA_VERSION) {
        Ok(SCHEMA_VERSION)
    } else {
        Err(ParseError::UnsupportedVersion { found })
    }
}

fn section_table<'a>(root: &'a toml::Table, name: &str) -> Result<&'a toml::Table, ParseError> {
    match root.get(name) {
        Some(value) => value.as_table().ok_or_else(|| ParseError::Field {
            key: name.to_owned(),
            message: "expected a table".to_owned(),
        }),
        None => Err(ParseError::MissingKey {
            key: name.to_owned(),
        }),
    }
}

fn check_unknown(table: &toml::Table, section: &str, known: &[&str]) -> Result<(), ParseError> {
    for field in table.keys() {
        if !known.contains(&field.as_str()) {
            return Err(ParseError::Field {
                key: format!("{section}.{field}"),
                message: "unknown field".to_owned(),
            });
        }
    }
    Ok(())
}

fn typed_value<T>(table: &toml::Table, section: &str, field: &str) -> Result<T, ParseError>
where
    T: DeserializeOwned,
{
    let key = format!("{section}.{field}");
    let value = table
        .get(field)
        .ok_or_else(|| ParseError::MissingKey { key: key.clone() })?;
    parse_value(value, &key)
}

fn optional_value<T>(
    table: &toml::Table,
    section: &str,
    field: &str,
) -> Result<Option<T>, ParseError>
where
    T: DeserializeOwned,
{
    let key = format!("{section}.{field}");
    match table.get(field) {
        Some(value) => parse_value(value, &key).map(Some),
        None => Ok(None),
    }
}

fn parse_value<T>(value: &toml::Value, key: &str) -> Result<T, ParseError>
where
    T: DeserializeOwned,
{
    value
        .clone()
        .try_into::<T>()
        .map_err(|error| ParseError::Field {
            key: key.to_owned(),
            message: error.message().to_owned(),
        })
}

fn parse_modem(root: &toml::Table) -> Result<ModemConfig, ParseError> {
    let table = section_table(root, "modem")?;
    check_unknown(table, "modem", &MODEM_FIELDS)?;
    Ok(ModemConfig {
        host: typed_value(table, "modem", "host")?,
        port: typed_value(table, "modem", "port")?,
        user: typed_value(table, "modem", "user")?,
        password: HiddenString::from(typed_value::<String>(table, "modem", "password")?),
        protocol: typed_value(table, "modem", "protocol")?,
    })
}

fn parse_connection(root: &toml::Table) -> Result<ConnectionConfig, ParseError> {
    let table = section_table(root, "connection")?;
    check_unknown(table, "connection", &CONNECTION_FIELDS)?;
    Ok(ConnectionConfig {
        timeout_secs: typed_value(table, "connection", "timeout_secs")?,
        min_request_interval_ms: typed_value(table, "connection", "min_request_interval_ms")?,
        ca_cert: typed_value(table, "connection", "ca_cert")?,
        verify_tls: typed_value(table, "connection", "verify_tls")?,
        saltrouter_compat: typed_value(table, "connection", "saltrouter_compat")?,
    })
}

fn parse_output(root: &toml::Table) -> Result<OutputConfig, ParseError> {
    let table = section_table(root, "output")?;
    check_unknown(table, "output", &OUTPUT_FIELDS)?;
    let format = typed_value::<OutputFormat>(table, "output", "format")?;
    let color = optional_value(table, "output", "color")?.unwrap_or_default();
    Ok(OutputConfig {
        format,
        color,
        colors: parse_colors(table)?,
    })
}

fn parse_colors(output: &toml::Table) -> Result<ColorsConfig, ParseError> {
    let Some(value) = output.get("colors") else {
        return Ok(ColorsConfig::default());
    };
    let table = value.as_table().ok_or_else(|| ParseError::Field {
        key: "output.colors".to_owned(),
        message: "expected a table".to_owned(),
    })?;
    check_unknown(table, "output.colors", &COLORS_FIELDS)?;
    let mut colors = ColorsConfig::default();
    apply_color(table, "heading", &mut colors.heading)?;
    apply_color(table, "key", &mut colors.key)?;
    apply_color(table, "string", &mut colors.string)?;
    apply_color(table, "number", &mut colors.number)?;
    apply_color(table, "boolean_true", &mut colors.boolean_true)?;
    apply_color(table, "boolean_false", &mut colors.boolean_false)?;
    apply_color(table, "null", &mut colors.null)?;
    apply_color(table, "info", &mut colors.info)?;
    apply_color(table, "ok", &mut colors.ok)?;
    apply_color(table, "warn", &mut colors.warn)?;
    apply_color(table, "error", &mut colors.error)?;
    apply_color(table, "muted", &mut colors.muted)?;
    Ok(colors)
}

fn apply_color(table: &toml::Table, field: &str, target: &mut ColorName) -> Result<(), ParseError> {
    if let Some(value) = optional_value(table, "output.colors", field)? {
        *target = value;
    }
    Ok(())
}

fn parse_daemon(root: &toml::Table) -> Result<DaemonConfig, ParseError> {
    let table = section_table(root, "daemon")?;
    check_unknown(table, "daemon", &DAEMON_FIELDS)?;
    Ok(DaemonConfig {
        interval_secs: typed_value(table, "daemon", "interval_secs")?,
        probe_timeout_secs: typed_value(table, "daemon", "probe_timeout_secs")?,
        failure_threshold: typed_value(table, "daemon", "failure_threshold")?,
        reboot_cooldown_secs: typed_value(table, "daemon", "reboot_cooldown_secs")?,
        max_reboots_per_run: typed_value(table, "daemon", "max_reboots_per_run")?,
        stuck_modem_cooldown_secs: typed_value(table, "daemon", "stuck_modem_cooldown_secs")?,
        scheduled_reboot_secs: typed_value(table, "daemon", "scheduled_reboot_secs")?,
        scheduled_reboot_weekday: typed_value(table, "daemon", "scheduled_reboot_weekday")?,
        scheduled_reboot_time: typed_value(table, "daemon", "scheduled_reboot_time")?,
        schedule_timezone: typed_value(table, "daemon", "schedule_timezone")?,
        interface: typed_value(table, "daemon", "interface")?,
        require_local_network_grant: typed_value(table, "daemon", "require_local_network_grant")?,
    })
}

fn parse_probes(root: &toml::Table) -> Result<ProbesConfig, ParseError> {
    let table = section_table(root, "probes")?;
    check_unknown(table, "probes", &PROBES_FIELDS)?;
    Ok(ProbesConfig {
        sites: typed_value(table, "probes", "sites")?,
    })
}

fn parse_control(root: &toml::Table) -> Result<ControlConfig, ParseError> {
    let table = section_table(root, "control")?;
    check_unknown(table, "control", &CONTROL_FIELDS)?;
    Ok(ControlConfig {
        socket_path: typed_value(table, "control", "socket_path")?,
    })
}

fn parse_logging(root: &toml::Table) -> Result<LoggingConfig, ParseError> {
    let table = section_table(root, "logging")?;
    check_unknown(table, "logging", &LOGGING_FIELDS)?;
    Ok(LoggingConfig {
        file: typed_value(table, "logging", "file")?,
        filter: typed_value(table, "logging", "filter")?,
        max_bytes: typed_value(table, "logging", "max_bytes")?,
        max_files: typed_value(table, "logging", "max_files")?,
    })
}

#[cfg(test)]
mod tests;

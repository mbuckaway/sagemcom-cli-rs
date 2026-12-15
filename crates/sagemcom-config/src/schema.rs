// SPDX-License-Identifier: MIT

//! Define the one configuration schema and its defaults.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::secret::HiddenString;

/// Set the configuration schema version that this build reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// Hold one complete configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Set the schema version of the document.
    pub schema_version: u32,
    /// Hold the modem connection settings.
    pub modem: ModemConfig,
    /// Hold the connection timing and TLS settings.
    pub connection: ConnectionConfig,
    /// Hold the command output settings.
    pub output: OutputConfig,
    /// Hold the daemon cycle and reboot settings.
    pub daemon: DaemonConfig,
    /// Hold the connectivity probe targets.
    pub probes: ProbesConfig,
    /// Hold the local control plane settings.
    pub control: ControlConfig,
    /// Hold the daemon log settings.
    pub logging: LoggingConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            modem: ModemConfig {
                host: String::new(),
                port: 80,
                user: String::new(),
                password: HiddenString::from(""),
                protocol: Protocol::Auto,
            },
            connection: ConnectionConfig {
                timeout_secs: 30.0,
                min_request_interval_ms: 500,
                ca_cert: String::new(),
                verify_tls: true,
                saltrouter_compat: false,
            },
            output: OutputConfig::default(),
            daemon: DaemonConfig {
                interval_secs: 60,
                probe_timeout_secs: 5,
                failure_threshold: 5,
                reboot_cooldown_secs: 1800,
                max_reboots_per_run: 12,
                stuck_modem_cooldown_secs: 21_600,
                scheduled_reboot_secs: 0,
                scheduled_reboot_weekday: String::new(),
                scheduled_reboot_time: String::new(),
                schedule_timezone: "system".to_owned(),
                interface: "auto".to_owned(),
                require_local_network_grant: true,
            },
            probes: ProbesConfig {
                sites: vec![
                    "https://www.google.com/generate_204".to_owned(),
                    "https://cloudflare.com/cdn-cgi/trace".to_owned(),
                    "https://example.com".to_owned(),
                ],
            },
            control: ControlConfig {
                socket_path: String::new(),
            },
            logging: LoggingConfig {
                file: String::new(),
                filter: "info".to_owned(),
                max_bytes: 10_485_760,
                max_files: 5,
            },
        }
    }
}

/// Hold the modem connection settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ModemConfig {
    /// Set the modem host name or address; it is required.
    pub host: String,
    /// Set the modem HTTP port.
    pub port: u16,
    /// Set the login user; it is required.
    pub user: String,
    /// Hold the login password; it is required.
    pub password: HiddenString,
    /// Select the API protocol.
    pub protocol: Protocol,
}

/// Select the modem API protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    /// Use the legacy API.
    Legacy,
    /// Use the REST API.
    Rest,
    /// Detect the API at connect time.
    Auto,
}

impl Protocol {
    /// Return the lowercase wire spelling.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Legacy => "legacy",
            Self::Rest => "rest",
            Self::Auto => "auto",
        }
    }
}

/// Hold the connection timing and TLS settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectionConfig {
    /// Set the total request timeout in seconds.
    pub timeout_secs: f64,
    /// Set the minimum milliseconds between API requests.
    pub min_request_interval_ms: u64,
    /// Set the extra certificate authority PEM path, or the empty string.
    pub ca_cert: String,
    /// Set whether the client verifies the TLS certificate.
    pub verify_tls: bool,
    /// Set whether the client uses the saltrouter-compatible login.
    pub saltrouter_compat: bool,
}

/// Hold the command output settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutputConfig {
    /// Select the output format.
    pub format: OutputFormat,
    /// Select when the renderer writes ANSI color.
    pub color: ColorMode,
    /// Hold the color for each output role.
    pub colors: ColorsConfig,
}

/// Select the command output format.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    /// Write human-readable text.
    #[default]
    Human,
    /// Write one JSON document.
    Json,
    /// Write indented JSON.
    Pretty,
    /// Write one JSON object per line.
    Jsonl,
    /// Write tab-separated rows.
    Tsv,
    /// Write unformatted values.
    Raw,
}

impl OutputFormat {
    /// List the accepted spellings in enum order.
    pub const ALL: [&'static str; 6] = ["human", "json", "pretty", "jsonl", "tsv", "raw"];

    /// Return the lowercase wire spelling.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Json => "json",
            Self::Pretty => "pretty",
            Self::Jsonl => "jsonl",
            Self::Tsv => "tsv",
            Self::Raw => "raw",
        }
    }
}

/// Report an output format that the parser does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownOutputFormat {
    /// Set the value that the parser rejected.
    pub value: String,
}

impl fmt::Display for UnknownOutputFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "unknown output format `{}`; expected one of {}",
            self.value,
            OutputFormat::ALL.join(", ")
        )
    }
}

impl std::error::Error for UnknownOutputFormat {}

impl FromStr for OutputFormat {
    type Err = UnknownOutputFormat;

    /// Parse one output format spelling.
    ///
    /// # Errors
    ///
    /// Return [`UnknownOutputFormat`] when the value is not one of
    /// [`OutputFormat::ALL`].
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "human" => Ok(Self::Human),
            "json" => Ok(Self::Json),
            "pretty" => Ok(Self::Pretty),
            "jsonl" => Ok(Self::Jsonl),
            "tsv" => Ok(Self::Tsv),
            "raw" => Ok(Self::Raw),
            other => Err(UnknownOutputFormat {
                value: other.to_owned(),
            }),
        }
    }
}

/// Select when the renderer writes ANSI color.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    /// Write color only when the stream is a TTY.
    #[default]
    Auto,
    /// Write color even when the stream is not a TTY.
    Always,
    /// Never write color.
    Never,
}

impl ColorMode {
    /// List the accepted spellings in enum order.
    pub const ALL: [&'static str; 3] = ["auto", "always", "never"];

    /// Return the lowercase wire spelling.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Always => "always",
            Self::Never => "never",
        }
    }
}

/// Report a color mode that the parser does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownColorMode {
    /// Set the value that the parser rejected.
    pub value: String,
}

impl fmt::Display for UnknownColorMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "unknown color mode `{}`; expected one of {}",
            self.value,
            ColorMode::ALL.join(", ")
        )
    }
}

impl std::error::Error for UnknownColorMode {}

impl FromStr for ColorMode {
    type Err = UnknownColorMode;

    /// Parse one color mode spelling.
    ///
    /// # Errors
    ///
    /// Return [`UnknownColorMode`] when the value is not one of
    /// [`ColorMode::ALL`].
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "auto" => Ok(Self::Auto),
            "always" => Ok(Self::Always),
            "never" => Ok(Self::Never),
            other => Err(UnknownColorMode {
                value: other.to_owned(),
            }),
        }
    }
}

/// Name one ANSI color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorName {
    /// Keep the terminal default color.
    Default,
    /// Use black.
    Black,
    /// Use red.
    Red,
    /// Use green.
    Green,
    /// Use yellow.
    Yellow,
    /// Use blue.
    Blue,
    /// Use magenta.
    Magenta,
    /// Use cyan.
    Cyan,
    /// Use white.
    White,
    /// Use bright red.
    BrightRed,
    /// Use bright green.
    BrightGreen,
    /// Use bright yellow.
    BrightYellow,
    /// Use bright blue.
    BrightBlue,
    /// Use bright magenta.
    BrightMagenta,
    /// Use bright cyan.
    BrightCyan,
    /// Use bright white.
    BrightWhite,
    /// Use grey, the ANSI bright black.
    Grey,
    /// Use bright black, an alias for grey.
    BrightBlack,
}

impl ColorName {
    /// List the accepted spellings in enum order.
    pub const ALL: [&'static str; 18] = [
        "default",
        "black",
        "red",
        "green",
        "yellow",
        "blue",
        "magenta",
        "cyan",
        "white",
        "brightred",
        "brightgreen",
        "brightyellow",
        "brightblue",
        "brightmagenta",
        "brightcyan",
        "brightwhite",
        "grey",
        "brightblack",
    ];

    /// Return the lowercase wire spelling.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Black => "black",
            Self::Red => "red",
            Self::Green => "green",
            Self::Yellow => "yellow",
            Self::Blue => "blue",
            Self::Magenta => "magenta",
            Self::Cyan => "cyan",
            Self::White => "white",
            Self::BrightRed => "brightred",
            Self::BrightGreen => "brightgreen",
            Self::BrightYellow => "brightyellow",
            Self::BrightBlue => "brightblue",
            Self::BrightMagenta => "brightmagenta",
            Self::BrightCyan => "brightcyan",
            Self::BrightWhite => "brightwhite",
            Self::Grey => "grey",
            Self::BrightBlack => "brightblack",
        }
    }
}

/// Report a color name that the parser does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownColorName {
    /// Set the value that the parser rejected.
    pub value: String,
}

impl fmt::Display for UnknownColorName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "unknown color name `{}`; expected one of {}",
            self.value,
            ColorName::ALL.join(", ")
        )
    }
}

impl std::error::Error for UnknownColorName {}

impl FromStr for ColorName {
    type Err = UnknownColorName;

    /// Parse one color name spelling.
    ///
    /// # Errors
    ///
    /// Return [`UnknownColorName`] when the value is not one of
    /// [`ColorName::ALL`].
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "default" => Ok(Self::Default),
            "black" => Ok(Self::Black),
            "red" => Ok(Self::Red),
            "green" => Ok(Self::Green),
            "yellow" => Ok(Self::Yellow),
            "blue" => Ok(Self::Blue),
            "magenta" => Ok(Self::Magenta),
            "cyan" => Ok(Self::Cyan),
            "white" => Ok(Self::White),
            "brightred" => Ok(Self::BrightRed),
            "brightgreen" => Ok(Self::BrightGreen),
            "brightyellow" => Ok(Self::BrightYellow),
            "brightblue" => Ok(Self::BrightBlue),
            "brightmagenta" => Ok(Self::BrightMagenta),
            "brightcyan" => Ok(Self::BrightCyan),
            "brightwhite" => Ok(Self::BrightWhite),
            "grey" => Ok(Self::Grey),
            "brightblack" => Ok(Self::BrightBlack),
            other => Err(UnknownColorName {
                value: other.to_owned(),
            }),
        }
    }
}

/// Hold the color for each output role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorsConfig {
    /// Set the color for section titles and table headers.
    pub heading: ColorName,
    /// Set the color for object keys and field labels.
    pub key: ColorName,
    /// Set the color for string values.
    pub string: ColorName,
    /// Set the color for numeric values.
    pub number: ColorName,
    /// Set the color for true values and on or active indicators.
    pub boolean_true: ColorName,
    /// Set the color for false values and off or inactive indicators.
    pub boolean_false: ColorName,
    /// Set the color for null and absent values.
    pub null: ColorName,
    /// Set the color for informational status lines.
    pub info: ColorName,
    /// Set the color for success results and write confirmations.
    pub ok: ColorName,
    /// Set the color for warning lines on stderr.
    pub warn: ColorName,
    /// Set the color for error lines on stderr and failed states.
    pub error: ColorName,
    /// Set the color for secondary text, markers and hints.
    pub muted: ColorName,
}

impl Default for ColorsConfig {
    fn default() -> Self {
        Self {
            heading: ColorName::BrightCyan,
            key: ColorName::BrightBlue,
            string: ColorName::Default,
            number: ColorName::BrightYellow,
            boolean_true: ColorName::BrightGreen,
            boolean_false: ColorName::BrightRed,
            null: ColorName::Grey,
            info: ColorName::BrightCyan,
            ok: ColorName::BrightGreen,
            warn: ColorName::BrightYellow,
            error: ColorName::BrightRed,
            muted: ColorName::Grey,
        }
    }
}

/// Hold the daemon cycle and reboot settings.
#[derive(Debug, Clone, PartialEq)]
pub struct DaemonConfig {
    /// Set the seconds between probe cycles.
    pub interval_secs: i64,
    /// Set the seconds to wait for one probe.
    pub probe_timeout_secs: i64,
    /// Set the consecutive failures before a reboot.
    pub failure_threshold: i64,
    /// Set the seconds between reboots.
    pub reboot_cooldown_secs: i64,
    /// Set the most reboots in one daemon run.
    pub max_reboots_per_run: i64,
    /// Set the seconds to quarantine a stuck modem.
    pub stuck_modem_cooldown_secs: i64,
    /// Set the repeat reboot interval in seconds.
    pub scheduled_reboot_secs: i64,
    /// Set the weekly reboot weekday, or the empty string.
    pub scheduled_reboot_weekday: String,
    /// Set the weekly reboot time as `HH:MM`, or the empty string.
    pub scheduled_reboot_time: String,
    /// Set the time zone for the weekly schedule, or `system`.
    pub schedule_timezone: String,
    /// Set the network interface to watch, or `auto`.
    pub interface: String,
    /// Set whether a reboot requires the local network grant.
    pub require_local_network_grant: bool,
}

/// Hold the connectivity probe targets.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbesConfig {
    /// Set the one to 16 absolute `http` or `https` URLs to probe.
    pub sites: Vec<String>,
}

/// Hold the local control plane settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlConfig {
    /// Set the Unix socket path, or the empty string for the default.
    pub socket_path: String,
}

/// Hold the daemon log settings.
#[derive(Debug, Clone, PartialEq)]
pub struct LoggingConfig {
    /// Set the log file path, or the empty string for the platform default.
    pub file: String,
    /// Set the log filter.
    pub filter: String,
    /// Set the log size in bytes that triggers one rotation.
    pub max_bytes: u64,
    /// Set the number of rotated files to keep.
    pub max_files: u64,
}

/// Hold the wire form of one configuration document.
///
/// The wire form keeps the password as plain text and derives the serde
/// implementations. The public [`Config`] holds a [`HiddenString`] instead, so
/// only this private type can cross a serialization boundary.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConfigFile {
    schema_version: u32,
    modem: ModemFile,
    connection: ConnectionFile,
    output: OutputFile,
    daemon: DaemonFile,
    probes: ProbesFile,
    control: ControlFile,
    logging: LoggingFile,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModemFile {
    host: String,
    port: u16,
    user: String,
    password: String,
    protocol: Protocol,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectionFile {
    timeout_secs: f64,
    min_request_interval_ms: u64,
    ca_cert: String,
    verify_tls: bool,
    saltrouter_compat: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OutputFile {
    format: OutputFormat,
    #[serde(default)]
    color: ColorMode,
    #[serde(default)]
    colors: ColorsFile,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct ColorsFile {
    heading: ColorName,
    key: ColorName,
    string: ColorName,
    number: ColorName,
    boolean_true: ColorName,
    boolean_false: ColorName,
    null: ColorName,
    info: ColorName,
    ok: ColorName,
    warn: ColorName,
    error: ColorName,
    muted: ColorName,
}

impl Default for ColorsFile {
    fn default() -> Self {
        Self::from(&ColorsConfig::default())
    }
}

impl From<&ColorsConfig> for ColorsFile {
    fn from(config: &ColorsConfig) -> Self {
        Self {
            heading: config.heading,
            key: config.key,
            string: config.string,
            number: config.number,
            boolean_true: config.boolean_true,
            boolean_false: config.boolean_false,
            null: config.null,
            info: config.info,
            ok: config.ok,
            warn: config.warn,
            error: config.error,
            muted: config.muted,
        }
    }
}

impl From<ColorsFile> for ColorsConfig {
    fn from(file: ColorsFile) -> Self {
        Self {
            heading: file.heading,
            key: file.key,
            string: file.string,
            number: file.number,
            boolean_true: file.boolean_true,
            boolean_false: file.boolean_false,
            null: file.null,
            info: file.info,
            ok: file.ok,
            warn: file.warn,
            error: file.error,
            muted: file.muted,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DaemonFile {
    interval_secs: i64,
    probe_timeout_secs: i64,
    failure_threshold: i64,
    reboot_cooldown_secs: i64,
    max_reboots_per_run: i64,
    stuck_modem_cooldown_secs: i64,
    scheduled_reboot_secs: i64,
    scheduled_reboot_weekday: String,
    scheduled_reboot_time: String,
    schedule_timezone: String,
    interface: String,
    require_local_network_grant: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbesFile {
    sites: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ControlFile {
    socket_path: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LoggingFile {
    file: String,
    filter: String,
    max_bytes: u64,
    max_files: u64,
}

impl From<&Config> for ConfigFile {
    fn from(config: &Config) -> Self {
        Self {
            schema_version: config.schema_version,
            modem: ModemFile {
                host: config.modem.host.clone(),
                port: config.modem.port,
                user: config.modem.user.clone(),
                password: config.modem.password.expose().to_owned(),
                protocol: config.modem.protocol,
            },
            connection: ConnectionFile {
                timeout_secs: config.connection.timeout_secs,
                min_request_interval_ms: config.connection.min_request_interval_ms,
                ca_cert: config.connection.ca_cert.clone(),
                verify_tls: config.connection.verify_tls,
                saltrouter_compat: config.connection.saltrouter_compat,
            },
            output: OutputFile {
                format: config.output.format,
                color: config.output.color,
                colors: ColorsFile::from(&config.output.colors),
            },
            daemon: DaemonFile {
                interval_secs: config.daemon.interval_secs,
                probe_timeout_secs: config.daemon.probe_timeout_secs,
                failure_threshold: config.daemon.failure_threshold,
                reboot_cooldown_secs: config.daemon.reboot_cooldown_secs,
                max_reboots_per_run: config.daemon.max_reboots_per_run,
                stuck_modem_cooldown_secs: config.daemon.stuck_modem_cooldown_secs,
                scheduled_reboot_secs: config.daemon.scheduled_reboot_secs,
                scheduled_reboot_weekday: config.daemon.scheduled_reboot_weekday.clone(),
                scheduled_reboot_time: config.daemon.scheduled_reboot_time.clone(),
                schedule_timezone: config.daemon.schedule_timezone.clone(),
                interface: config.daemon.interface.clone(),
                require_local_network_grant: config.daemon.require_local_network_grant,
            },
            probes: ProbesFile {
                sites: config.probes.sites.clone(),
            },
            control: ControlFile {
                socket_path: config.control.socket_path.clone(),
            },
            logging: LoggingFile {
                file: config.logging.file.clone(),
                filter: config.logging.filter.clone(),
                max_bytes: config.logging.max_bytes,
                max_files: config.logging.max_files,
            },
        }
    }
}

impl From<ConfigFile> for Config {
    fn from(file: ConfigFile) -> Self {
        Self {
            schema_version: file.schema_version,
            modem: ModemConfig {
                host: file.modem.host,
                port: file.modem.port,
                user: file.modem.user,
                password: HiddenString::from(file.modem.password),
                protocol: file.modem.protocol,
            },
            connection: ConnectionConfig {
                timeout_secs: file.connection.timeout_secs,
                min_request_interval_ms: file.connection.min_request_interval_ms,
                ca_cert: file.connection.ca_cert,
                verify_tls: file.connection.verify_tls,
                saltrouter_compat: file.connection.saltrouter_compat,
            },
            output: OutputConfig {
                format: file.output.format,
                color: file.output.color,
                colors: ColorsConfig::from(file.output.colors),
            },
            daemon: DaemonConfig {
                interval_secs: file.daemon.interval_secs,
                probe_timeout_secs: file.daemon.probe_timeout_secs,
                failure_threshold: file.daemon.failure_threshold,
                reboot_cooldown_secs: file.daemon.reboot_cooldown_secs,
                max_reboots_per_run: file.daemon.max_reboots_per_run,
                stuck_modem_cooldown_secs: file.daemon.stuck_modem_cooldown_secs,
                scheduled_reboot_secs: file.daemon.scheduled_reboot_secs,
                scheduled_reboot_weekday: file.daemon.scheduled_reboot_weekday,
                scheduled_reboot_time: file.daemon.scheduled_reboot_time,
                schedule_timezone: file.daemon.schedule_timezone,
                interface: file.daemon.interface,
                require_local_network_grant: file.daemon.require_local_network_grant,
            },
            probes: ProbesConfig {
                sites: file.probes.sites,
            },
            control: ControlConfig {
                socket_path: file.control.socket_path,
            },
            logging: LoggingConfig {
                file: file.logging.file,
                filter: file.logging.filter,
                max_bytes: file.logging.max_bytes,
                max_files: file.logging.max_files,
            },
        }
    }
}

#[cfg(test)]
mod tests;

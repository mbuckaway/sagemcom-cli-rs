// SPDX-License-Identifier: MIT

//! Load, validate and write `daemon.toml`, and load the password.
//!
//! `daemon.toml` is strict: an unknown key is rejected so a typo cannot be
//! ignored silently (`DESIGN.md` §10.1). The password is not a field. It comes
//! from `SAGEMCOM_PASSWORD`, `SAGEMCOM_PW`, or a `.env` file, and the secret
//! type always redacts it in `Debug` output.
//!
//! `PUT /v1/config` persists with the same commented `template` that
//! `sagemcom-daemon init` writes. The canonical template replaces any operator
//! comments in the file on the first successful write; the values are kept, the
//! prose is normalized.

use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Set the name of the primary password variable (`DESIGN.md` §10.1).
pub const PASSWORD_ENV: &str = "SAGEMCOM_PASSWORD";
/// Set the name of the fallback password variable (`DESIGN.md` §10.1).
pub const PASSWORD_ENV_FALLBACK: &str = "SAGEMCOM_PW";
/// Set the default check interval in seconds (`DESIGN.md` §10.1).
pub const DEFAULT_INTERVAL_SECS: i64 = 60;
/// Set the default probe timeout in seconds (`DESIGN.md` §10.1).
pub const DEFAULT_PROBE_TIMEOUT_SECS: i64 = 5;
/// Set the default consecutive-failure threshold (`DESIGN.md` §10.1).
pub const DEFAULT_FAILURE_THRESHOLD: i64 = 5;
/// Set the default reboot cooldown in seconds (`DESIGN.md` §10.1).
pub const DEFAULT_REBOOT_COOLDOWN_SECS: i64 = 1800;
/// Set the default reboot cap for one daemon run (`DESIGN.md` §10.1).
pub const DEFAULT_MAX_REBOOTS_PER_RUN: i64 = 12;
/// Set the default periodic-reboot interval; `0` disables it (`DESIGN.md` §10.1).
pub const DEFAULT_SCHEDULED_REBOOT_SECS: i64 = 0;
/// Set the default minimum milliseconds between two modem API requests.
pub const DEFAULT_API_MIN_INTERVAL_MS: i64 = 500;
/// Set the default stuck-modem cooldown in seconds, six hours.
pub const STUCK_COOLDOWN_DEFAULT_SECS: i64 = 21_600;
/// Select the first usable interface (`DESIGN.md` §10.4).
pub const AUTO_INTERFACE: &str = "auto";
/// Set the default modem port (`DESIGN.md` §10.1).
pub const DEFAULT_MODEM_PORT: i64 = 80;
/// Set the default modem user (`DESIGN.md` §10.1).
pub const DEFAULT_MODEM_USER: &str = "admin";
/// List the default probe sites (`DESIGN.md` §10.1).
pub const DEFAULT_SITES: [&str; 3] = [
    "https://www.google.com/generate_204",
    "https://cloudflare.com/cdn-cgi/trace",
    "https://example.com",
];

/// Set the maximum number of probe sites one configuration may list.
const MAX_SITES: usize = 16;
/// Set the maximum length of one probe site URL.
const MAX_SITE_URL_LEN: usize = 2_048;
/// Set the longest check interval in seconds; a longer wait cannot overflow.
const MAX_INTERVAL_SECS: i64 = 86_400;
/// Set the longest periodic-reboot interval in seconds, 30 days (`DESIGN.md` §10.1).
const MAX_SCHEDULED_REBOOT_SECS: i64 = 2_592_000;
/// Set the longest modem API request interval in milliseconds, one day.
const MAX_API_MIN_INTERVAL_MS: i64 = 86_400_000;
/// Set the longest stuck-modem cooldown in seconds, 30 days.
const MAX_STUCK_COOLDOWN_SECS: i64 = 2_592_000;

/// Set the longest socket path that a Unix-domain address can hold on Linux.
#[cfg(target_os = "linux")]
pub(crate) const MAX_SOCKET_PATH: usize = 107;

/// Set the longest socket path that a Unix-domain address can hold on macOS.
#[cfg(not(target_os = "linux"))]
pub(crate) const MAX_SOCKET_PATH: usize = 103;

/// Set the socket path used when the platform gives no private directory.
///
/// The runbook tells the operator to set `control.socket_path` when neither
/// `XDG_RUNTIME_DIR` nor `HOME` is set, because a world-writable parent is
/// rejected.
const FALLBACK_SOCKET_PATH: &str = "/tmp/sagemcom-daemon.sock";

const FIELD_INTERVAL: &str = "daemon.interval_secs";
const FIELD_API_MIN_INTERVAL: &str = "daemon.api_min_interval_ms";
const FIELD_PROBE_TIMEOUT: &str = "daemon.probe_timeout_secs";
const FIELD_THRESHOLD: &str = "daemon.failure_threshold";
const FIELD_COOLDOWN: &str = "daemon.reboot_cooldown_secs";
const FIELD_STUCK_COOLDOWN: &str = "daemon.stuck_modem_cooldown_secs";
const FIELD_CAP: &str = "daemon.max_reboots_per_run";
const FIELD_SCHEDULED: &str = "daemon.scheduled_reboot_secs";
const FIELD_SCHEDULED_WEEKDAY: &str = "daemon.scheduled_reboot_weekday";
const FIELD_SCHEDULED_TIME: &str = "daemon.scheduled_reboot_time";
const FIELD_INTERFACE: &str = "daemon.interface";
const FIELD_HOST: &str = "modem.host";
const FIELD_PORT: &str = "modem.port";
const FIELD_USER: &str = "modem.user";
const FIELD_SITES: &str = "probes.sites";
const FIELD_SOCKET: &str = "control.socket_path";

/// Select the operating system that fixes the platform paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// Use the macOS home-directory paths.
    MacOs,
    /// Use the Linux XDG paths.
    Linux,
}

/// Hold the whole `daemon.toml` document.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DaemonConfig {
    /// Hold the `[daemon]` table.
    pub daemon: DaemonSection,
    /// Hold the `[modem]` table.
    pub modem: ModemSection,
    /// Hold the `[probes]` table.
    pub probes: ProbesSection,
    /// Hold the `[control]` table.
    pub control: ControlSection,
}

/// Hold the `[daemon]` table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DaemonSection {
    /// Set the seconds between two checks.
    pub interval_secs: i64,
    /// Set the minimum milliseconds between two modem API requests; `0` disables the limit.
    pub api_min_interval_ms: i64,
    /// Set the seconds a probe may take before it fails.
    pub probe_timeout_secs: i64,
    /// Set the consecutive failed cycles that trigger a reboot.
    pub failure_threshold: i64,
    /// Set the seconds after a reboot that suppress another one.
    pub reboot_cooldown_secs: i64,
    /// Set the seconds that a stuck modem is quarantined; `0` disables the quarantine.
    pub stuck_modem_cooldown_secs: i64,
    /// Set the reboot cap for one daemon run.
    pub max_reboots_per_run: i64,
    /// Set the seconds between periodic reboots; `0` disables them.
    pub scheduled_reboot_secs: i64,
    /// Set the weekday of the weekly reboot; empty disables it.
    pub scheduled_reboot_weekday: String,
    /// Set the local time of the weekly reboot as `HH:MM`; empty disables it.
    pub scheduled_reboot_time: String,
    /// Set `"auto"` or one interface name.
    pub interface: String,
}

/// Hold the `[modem]` table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModemSection {
    /// Set the modem host; it has no default.
    pub host: String,
    /// Set the modem port.
    pub port: i64,
    /// Set the login user.
    pub user: String,
}

/// Hold the `[probes]` table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProbesSection {
    /// Set the probe site URLs; the site step fails only when every one fails.
    pub sites: Vec<String>,
}

/// Hold the `[control]` table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ControlSection {
    /// Set the control socket path.
    pub socket_path: PathBuf,
}

/// Hold a partial `daemon.toml` update from `PUT /v1/config`.
///
/// Every field is optional: an absent key keeps the current value. The patch
/// is strict at every level, so an unknown key is rejected rather than
/// ignored (`DESIGN.md` §11.2).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ConfigPatch {
    /// Hold a `[daemon]` update.
    daemon: Option<DaemonPatch>,
    /// Hold a `[modem]` update.
    modem: Option<ModemPatch>,
    /// Hold a `[probes]` update.
    probes: Option<ProbesPatch>,
    /// Hold a `[control]` update.
    control: Option<ControlPatch>,
}

/// Hold the optional `[daemon]` fields of one patch.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct DaemonPatch {
    interval_secs: Option<i64>,
    api_min_interval_ms: Option<i64>,
    probe_timeout_secs: Option<i64>,
    failure_threshold: Option<i64>,
    reboot_cooldown_secs: Option<i64>,
    stuck_modem_cooldown_secs: Option<i64>,
    max_reboots_per_run: Option<i64>,
    scheduled_reboot_secs: Option<i64>,
    scheduled_reboot_weekday: Option<String>,
    scheduled_reboot_time: Option<String>,
    interface: Option<String>,
}

/// Hold the optional `[modem]` fields of one patch.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ModemPatch {
    host: Option<String>,
    port: Option<i64>,
    user: Option<String>,
}

/// Hold the optional `[probes]` fields of one patch.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ProbesPatch {
    sites: Option<Vec<String>>,
}

/// Hold the optional `[control]` fields of one patch.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ControlPatch {
    socket_path: Option<PathBuf>,
}

/// Report a rejected configuration patch.
///
/// `field` names the JSON path when the source can name one, such as
/// `daemon.interval_secs` or `probes.sites[0]`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub(crate) struct PatchError {
    /// Set the dotted JSON path that the error names.
    pub(crate) field: Option<String>,
    /// Set the requirement that the patch failed.
    pub(crate) message: String,
}

impl PatchError {
    /// Build an error that names one JSON path.
    fn named(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: Some(field.into()),
            message: message.into(),
        }
    }

    /// Build an error that cannot name a path.
    fn unnamed(message: impl Into<String>) -> Self {
        Self {
            field: None,
            message: message.into(),
        }
    }

    /// Map one validated field failure to its JSON path.
    fn from_validation(error: ConfigError) -> Self {
        match error {
            ConfigError::Invalid { field, message } => Self::named(field, message),
            other => Self::unnamed(other.to_string()),
        }
    }
}

/// Hold the configuration that a patch produced and its restart requirement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConfigUpdate {
    /// Hold the merged and validated configuration.
    pub(crate) config: DaemonConfig,
    /// Report whether the patch named `control.socket_path` or changed
    /// `daemon.api_min_interval_ms`, both of which are baked in at startup.
    pub(crate) restart_required: bool,
}

/// Report a configuration file that cannot be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("cannot write {path}: {message}")]
pub(crate) struct PersistError {
    /// Set the configuration path.
    path: PathBuf,
    /// Set the operating-system message.
    message: String,
}

impl PersistError {
    /// Build an error for one failed write.
    fn new(path: &Path, error: &std::io::Error) -> Self {
        Self {
            path: path.to_path_buf(),
            message: error.to_string(),
        }
    }
}

/// Hold one loaded configuration and the source that supplied it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedConfig {
    /// Hold the parsed configuration, or the defaults when the file is absent.
    pub config: DaemonConfig,
    /// Set when the file was absent and the defaults were used.
    pub used_defaults: bool,
}

/// Report an invalid configuration, or a file that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// Report one field that failed validation.
    #[error("{field} {message}")]
    Invalid {
        /// Set the dotted field name, such as `daemon.interval_secs`.
        field: &'static str,
        /// Set the requirement that the field failed.
        message: String,
    },
    /// Report a configuration file that cannot be read.
    #[error("cannot read {path}: {message}")]
    Read {
        /// Set the configuration path.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
    /// Report a configuration file that is not valid TOML or fails the schema.
    #[error("cannot parse {path}: {message}")]
    Parse {
        /// Set the configuration path.
        path: PathBuf,
        /// Set the parser message.
        message: String,
    },
}

/// Report a password that no source supplies.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecretError {
    /// Report that no environment variable or env file holds a password.
    #[error("no password found; set SAGEMCOM_PASSWORD or SAGEMCOM_PW, or add one to a .env file")]
    Missing,
    /// Report an env file that grants group or other access.
    #[error("the env file {path} is readable by group or other; run `chmod 600 {path}`")]
    LooseEnvFile {
        /// Set the env file path.
        path: PathBuf,
    },
    /// Report an env file that cannot be read.
    #[error("cannot read the env file {path}: {message}")]
    ReadEnvFile {
        /// Set the env file path.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
}

/// Report that `init` cannot write the template.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InitError {
    /// Report that the file exists and `--force` was absent.
    #[error("{path} already exists; pass --force to overwrite it")]
    AlreadyExists {
        /// Set the existing configuration path.
        path: PathBuf,
    },
    /// Report a file or directory that cannot be written.
    #[error("cannot write {path}: {message}")]
    Write {
        /// Set the path that failed.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
}

impl Default for DaemonSection {
    fn default() -> Self {
        Self {
            interval_secs: DEFAULT_INTERVAL_SECS,
            api_min_interval_ms: DEFAULT_API_MIN_INTERVAL_MS,
            probe_timeout_secs: DEFAULT_PROBE_TIMEOUT_SECS,
            failure_threshold: DEFAULT_FAILURE_THRESHOLD,
            reboot_cooldown_secs: DEFAULT_REBOOT_COOLDOWN_SECS,
            stuck_modem_cooldown_secs: STUCK_COOLDOWN_DEFAULT_SECS,
            max_reboots_per_run: DEFAULT_MAX_REBOOTS_PER_RUN,
            scheduled_reboot_secs: DEFAULT_SCHEDULED_REBOOT_SECS,
            scheduled_reboot_weekday: String::new(),
            scheduled_reboot_time: String::new(),
            interface: AUTO_INTERFACE.to_owned(),
        }
    }
}

impl Default for ModemSection {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: DEFAULT_MODEM_PORT,
            user: DEFAULT_MODEM_USER.to_owned(),
        }
    }
}

impl Default for ProbesSection {
    fn default() -> Self {
        Self {
            sites: DEFAULT_SITES
                .iter()
                .map(|site| (*site).to_owned())
                .collect(),
        }
    }
}

impl Default for ControlSection {
    fn default() -> Self {
        Self {
            socket_path: default_socket_path(current_platform(), &process_env),
        }
    }
}

/// Read one process environment value.
///
/// This is the only place that reads the process environment, so a unit test
/// passes its own lookup function instead.
#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "the config module is the one reader of the process environment"
)]
pub fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Return the socket path that the platform uses by default.
#[must_use]
pub fn default_socket_path(platform: Platform, env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    match platform {
        Platform::MacOs => home_path(env).map_or_else(
            || PathBuf::from(FALLBACK_SOCKET_PATH),
            |home| home.join("Library/Application Support/sagemcom/daemon.sock"),
        ),
        Platform::Linux => env("XDG_RUNTIME_DIR")
            .filter(|directory| !directory.is_empty())
            .map_or_else(
                || linux_fallback_socket_path(env),
                |directory| Path::new(&directory).join("sagemcom-daemon.sock"),
            ),
    }
}

/// Return the private socket path used when Linux has no `XDG_RUNTIME_DIR`.
///
/// `$HOME/.local/state/sagemcom/daemon.sock` has a parent that the daemon can
/// create with mode 0700, so the default passes the socket validation. The
/// `/tmp` path is reached only when the environment supplies no home either.
fn linux_fallback_socket_path(env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    home_path(env).map_or_else(
        || PathBuf::from(FALLBACK_SOCKET_PATH),
        |home| home.join(".local/state/sagemcom/daemon.sock"),
    )
}

/// Return the config path from `$XDG_CONFIG_HOME`, or from `$HOME`.
#[must_use]
pub fn default_config_path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let xdg = env("XDG_CONFIG_HOME")
        .filter(|directory| !directory.is_empty())
        .map(|directory| Path::new(&directory).join("sagemcom/daemon.toml"));
    xdg.or_else(|| home_path(env).map(|home| home.join(".config/sagemcom/daemon.toml")))
}

/// Return `--config` when it is set, else the default config path.
#[must_use]
pub fn resolve_config_path(
    flag: Option<&Path>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Option<PathBuf> {
    flag.map(Path::to_path_buf)
        .or_else(|| default_config_path(env))
}

/// Return the default `.env` path under `$HOME`.
#[must_use]
pub fn default_env_file(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    home_path(env).map(|home| home.join(".config/sagemcom/.env"))
}

/// Return the home directory when the environment supplies one.
pub(crate) fn home_path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

#[cfg(target_os = "macos")]
pub(crate) const fn current_platform() -> Platform {
    Platform::MacOs
}

#[cfg(not(target_os = "macos"))]
pub(crate) const fn current_platform() -> Platform {
    Platform::Linux
}

impl DaemonConfig {
    /// Check every field and return the first field that fails.
    ///
    /// # Errors
    ///
    /// Return [`ConfigError::Invalid`] for the first field that breaks its
    /// range, presence or platform rule.
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.daemon.validate()?;
        self.modem.validate()?;
        self.probes.validate()?;
        self.control.validate()
    }
}

impl DaemonSection {
    fn validate(&self) -> Result<(), ConfigError> {
        require_interval(FIELD_INTERVAL, self.interval_secs)?;
        require_api_min_interval(FIELD_API_MIN_INTERVAL, self.api_min_interval_ms)?;
        require_positive(FIELD_PROBE_TIMEOUT, self.probe_timeout_secs)?;
        require_positive(FIELD_THRESHOLD, self.failure_threshold)?;
        require_non_negative(FIELD_COOLDOWN, self.reboot_cooldown_secs)?;
        require_stuck_cooldown(FIELD_STUCK_COOLDOWN, self.stuck_modem_cooldown_secs)?;
        require_positive(FIELD_CAP, self.max_reboots_per_run)?;
        require_scheduled(FIELD_SCHEDULED, self.scheduled_reboot_secs)?;
        self.validate_weekly_schedule()?;
        self.validate_interface()
    }

    /// Check the weekly weekday and time as one pair.
    ///
    /// Both keys empty disable the weekly timer. One empty key is an error, so
    /// an operator cannot arm half a schedule. A set pair replaces the
    /// seconds timer, so a positive interval is ambiguous.
    fn validate_weekly_schedule(&self) -> Result<(), ConfigError> {
        let weekday = self.scheduled_reboot_weekday.trim();
        let time = self.scheduled_reboot_time.trim();
        if weekday.is_empty() && time.is_empty() {
            return Ok(());
        }
        if weekday.is_empty() {
            return Err(invalid(
                FIELD_SCHEDULED_WEEKDAY,
                "must be set with daemon.scheduled_reboot_time",
            ));
        }
        if time.is_empty() {
            return Err(invalid(
                FIELD_SCHEDULED_TIME,
                "must be set with daemon.scheduled_reboot_weekday",
            ));
        }
        crate::schedule::WeeklySchedule::parse(weekday, time)
            .map_err(|error| weekly_schedule_error(&error))?;
        if self.scheduled_reboot_secs > 0 {
            return Err(invalid(
                FIELD_SCHEDULED,
                "must be 0 when daemon.scheduled_reboot_weekday and daemon.scheduled_reboot_time are set",
            ));
        }
        Ok(())
    }

    fn validate_interface(&self) -> Result<(), ConfigError> {
        if self.interface == AUTO_INTERFACE || interface_exists(&self.interface) {
            return Ok(());
        }
        Err(invalid(
            FIELD_INTERFACE,
            "must be \"auto\" or an existing interface",
        ))
    }
}

impl ModemSection {
    fn validate(&self) -> Result<(), ConfigError> {
        require_non_empty(
            FIELD_HOST,
            &self.host,
            "must not be empty; run `sagemcom-daemon init` to write a template",
        )?;
        require_port(FIELD_PORT, self.port)?;
        require_non_empty(FIELD_USER, &self.user, "must not be empty")
    }
}

impl ProbesSection {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.sites.is_empty() {
            return Err(invalid(FIELD_SITES, "must not be empty"));
        }
        if self.sites.len() > MAX_SITES {
            return Err(invalid(
                FIELD_SITES,
                format!("must hold at most {MAX_SITES} entries"),
            ));
        }
        if self.sites.iter().any(|site| site.len() > MAX_SITE_URL_LEN) {
            return Err(invalid(
                FIELD_SITES,
                format!("each URL must be at most {MAX_SITE_URL_LEN} characters"),
            ));
        }
        if let Some(site) = self.sites.iter().find(|site| !is_probe_url(site)) {
            return Err(invalid(
                FIELD_SITES,
                format!("{site} is not an absolute http or https URL"),
            ));
        }
        Ok(())
    }
}

impl ControlSection {
    fn validate(&self) -> Result<(), ConfigError> {
        validate_socket_path(&self.socket_path)
    }
}

/// Build one field error.
fn invalid(field: &'static str, message: impl Into<String>) -> ConfigError {
    ConfigError::Invalid {
        field,
        message: message.into(),
    }
}

/// Map one schedule parse failure to the field that holds the bad value.
fn weekly_schedule_error(error: &crate::schedule::ScheduleError) -> ConfigError {
    let field = match error {
        crate::schedule::ScheduleError::Weekday { .. } => FIELD_SCHEDULED_WEEKDAY,
        crate::schedule::ScheduleError::Time { .. } => FIELD_SCHEDULED_TIME,
    };
    invalid(field, error.to_string())
}

fn require_positive(field: &'static str, value: i64) -> Result<(), ConfigError> {
    if value > 0 {
        return Ok(());
    }
    Err(invalid(field, "must be greater than 0"))
}

/// Require the check interval to stay inside the bounded range.
///
/// The upper bound keeps the loop's `Instant::now() + interval` arithmetic in
/// range, so a large `PUT /v1/config` value cannot make the next deadline
/// panic.
fn require_interval(field: &'static str, value: i64) -> Result<(), ConfigError> {
    if (1..=MAX_INTERVAL_SECS).contains(&value) {
        return Ok(());
    }
    Err(invalid(
        field,
        format!("must be in 1..={MAX_INTERVAL_SECS}"),
    ))
}

fn require_non_negative(field: &'static str, value: i64) -> Result<(), ConfigError> {
    if value >= 0 {
        return Ok(());
    }
    Err(invalid(field, "must be greater than or equal to 0"))
}

/// Require the modem API request interval inside the disabled-to-one-day range.
///
/// Zero disables the limiter, so it is the only accepted non-positive value.
/// The upper bound keeps the millisecond value inside a `u64` conversion.
fn require_api_min_interval(field: &'static str, value: i64) -> Result<(), ConfigError> {
    require_bounded(field, value, MAX_API_MIN_INTERVAL_MS)
}

/// Require the stuck cooldown inside the disabled-to-30-day range.
///
/// Zero disables the quarantine, so it is the only accepted non-positive value.
fn require_stuck_cooldown(field: &'static str, value: i64) -> Result<(), ConfigError> {
    require_bounded(field, value, MAX_STUCK_COOLDOWN_SECS)
}

/// Require a periodic-reboot interval inside the disabled-to-30-day range.
///
/// Zero disables the timer, so it is the only accepted non-positive value. The
/// upper bound keeps the timer's `Instant + interval` arithmetic in range.
fn require_scheduled(field: &'static str, value: i64) -> Result<(), ConfigError> {
    require_bounded(field, value, MAX_SCHEDULED_REBOOT_SECS)
}

/// Require a value inside `0..=max`.
fn require_bounded(field: &'static str, value: i64, max: i64) -> Result<(), ConfigError> {
    if (0..=max).contains(&value) {
        return Ok(());
    }
    Err(invalid(field, format!("must be in 0..={max}")))
}

fn require_non_empty(
    field: &'static str,
    value: &str,
    message: &'static str,
) -> Result<(), ConfigError> {
    if value.trim().is_empty() {
        return Err(invalid(field, message));
    }
    Ok(())
}

fn require_port(field: &'static str, value: i64) -> Result<(), ConfigError> {
    if (1..=65_535).contains(&value) {
        return Ok(());
    }
    Err(invalid(field, "must be in 1..=65535"))
}

/// Return whether `name` is one of the host interfaces.
fn interface_exists(name: &str) -> bool {
    if_addrs::get_if_addrs()
        .is_ok_and(|interfaces| interfaces.iter().any(|interface| interface.name == name))
}

/// Return whether `value` is an absolute `http` or `https` URL with a host.
fn is_probe_url(value: &str) -> bool {
    reqwest::Url::parse(value).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.host_str().is_some_and(|host| !host.is_empty())
    })
}

/// Return an error unless the socket parent is absent or private.
///
/// The parent is created 0700 at bind time, so a missing parent is accepted.
/// The owner check runs at bind time too (`DESIGN.md` §11.1). The path length is
/// checked here, so `PUT /v1/config` cannot persist a path that the next start
/// would refuse with exit 2; [`crate::control::bind`] keeps its own check as
/// defence.
fn validate_socket_path(path: &Path) -> Result<(), ConfigError> {
    let length = path.as_os_str().len();
    if length > MAX_SOCKET_PATH {
        return Err(invalid(
            FIELD_SOCKET,
            format!("must be at most {MAX_SOCKET_PATH} bytes; this path is {length}"),
        ));
    }
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    if parent.as_os_str().is_empty() {
        return Ok(());
    }
    let metadata = match fs::metadata(parent) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(invalid(
                FIELD_SOCKET,
                format!("cannot read the parent directory: {error}"),
            ));
        }
    };
    if !metadata.is_dir() {
        return Err(invalid(FIELD_SOCKET, "parent must be a directory"));
    }
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(invalid(FIELD_SOCKET, "parent must be private (mode 0700)"));
    }
    Ok(())
}

/// Read and parse one configuration file, or return the defaults.
///
/// # Errors
///
/// Return [`ConfigError::Read`] when the file exists but cannot be read, and
/// [`ConfigError::Parse`] when it is not valid TOML or holds an unknown key. A
/// missing file is not an error: it returns the defaults with
/// [`LoadedConfig::used_defaults`] set.
pub fn load_config(path: &Path) -> Result<LoadedConfig, ConfigError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(LoadedConfig {
                config: DaemonConfig::default(),
                used_defaults: true,
            });
        }
        Err(error) => {
            return Err(ConfigError::Read {
                path: path.to_path_buf(),
                message: error.to_string(),
            });
        }
    };
    let config = toml::from_str::<DaemonConfig>(&text).map_err(|error| ConfigError::Parse {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    Ok(LoadedConfig {
        config,
        used_defaults: false,
    })
}

/// Parse one `PUT /v1/config` body into a strict patch.
///
/// The raw [`Value`] is scanned before the typed parse: a JSON `null` anywhere
/// is rejected first, naming its path, then an unknown key at any level is
/// rejected. Only then does the typed [`ConfigPatch`] parse run, so the
/// `deny_unknown_fields` attributes are a second line of defence.
///
/// # Errors
///
/// Return [`PatchError`] for a `null`, an unknown key, a value that is not an
/// object where one is required, or a body the patch type cannot parse.
pub(crate) fn parse_patch(value: &Value) -> Result<ConfigPatch, PatchError> {
    let mut path = String::new();
    scan_nulls(value, &mut path)?;
    scan_keys(value)?;
    serde_json::from_value(value.clone()).map_err(|error| PatchError::unnamed(error.to_string()))
}

/// Reject any JSON `null`, naming the path of the first one.
fn scan_nulls(value: &Value, path: &mut String) -> Result<(), PatchError> {
    match value {
        Value::Null => {
            let field = if path.is_empty() {
                "body"
            } else {
                path.as_str()
            };
            return Err(PatchError::named(
                field,
                "must not be null; send a full value",
            ));
        }
        Value::Object(entries) => {
            for (key, child) in entries {
                let saved = path.len();
                append_key(path, key);
                scan_nulls(child, path)?;
                path.truncate(saved);
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                let saved = path.len();
                path.push('[');
                path.push_str(&index.to_string());
                path.push(']');
                scan_nulls(child, path)?;
                path.truncate(saved);
            }
        }
        _ => {}
    }
    Ok(())
}

/// Append one object key to a dotted JSON path.
fn append_key(path: &mut String, key: &str) {
    if !path.is_empty() {
        path.push('.');
    }
    path.push_str(key);
}

/// Reject any key that the patch schema does not support, naming its path.
fn scan_keys(value: &Value) -> Result<(), PatchError> {
    let Some(object) = value.as_object() else {
        return Err(PatchError::named("body", "must be a JSON object"));
    };
    check_keys(object, "", &TOP_LEVEL_FIELDS)?;
    check_section(object.get("daemon"), "daemon", &DAEMON_FIELDS)?;
    check_section(object.get("modem"), "modem", &MODEM_FIELDS)?;
    check_section(object.get("probes"), "probes", &PROBES_FIELDS)?;
    check_section(object.get("control"), "control", &CONTROL_FIELDS)
}

/// Reject an unknown key inside one present section.
fn check_section(value: Option<&Value>, name: &str, allowed: &[&str]) -> Result<(), PatchError> {
    let Some(value) = value else {
        return Ok(());
    };
    let Some(object) = value.as_object() else {
        return Err(PatchError::named(name, "must be a JSON object"));
    };
    check_keys(object, name, allowed)
}

/// Reject any key of one object that the allowed list does not hold.
fn check_keys(
    object: &Map<String, Value>,
    prefix: &str,
    allowed: &[&str],
) -> Result<(), PatchError> {
    for key in object.keys() {
        if allowed.contains(&key.as_str()) {
            continue;
        }
        let mut field = String::new();
        append_key(&mut field, prefix);
        append_key(&mut field, key);
        return Err(PatchError::named(
            field,
            "is not a supported key; remove it or send a known field",
        ));
    }
    Ok(())
}

/// Set the keys that the top-level patch accepts.
const TOP_LEVEL_FIELDS: [&str; 4] = ["daemon", "modem", "probes", "control"];
/// Set the keys that the `[daemon]` patch accepts.
const DAEMON_FIELDS: [&str; 11] = [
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
];
/// Set the keys that the `[modem]` patch accepts.
const MODEM_FIELDS: [&str; 3] = ["host", "port", "user"];
/// Set the keys that the `[probes]` patch accepts.
const PROBES_FIELDS: [&str; 1] = ["sites"];
/// Set the keys that the `[control]` patch accepts.
const CONTROL_FIELDS: [&str; 1] = ["socket_path"];

/// Merge one patch onto a configuration and validate the whole result.
///
/// Only the `Some` fields move; every absent key keeps its current value. The
/// whole merged configuration is validated, so a value that is legal alone but
/// illegal in context is rejected too. A `control.socket_path` that is not
/// UTF-8 is rejected because the TOML template cannot hold it. The result asks
/// for a restart when the patch names the socket path or changes the API
/// pacing, because both are fixed when the daemon starts.
///
/// # Errors
///
/// Return [`PatchError`] naming the first field that fails, or the socket path
/// that is not UTF-8.
pub(crate) fn update_from_patch(
    current: &DaemonConfig,
    patch: &ConfigPatch,
) -> Result<ConfigUpdate, PatchError> {
    let mut config = current.clone();
    if let Some(daemon) = &patch.daemon {
        merge_daemon(&mut config.daemon, daemon);
    }
    if let Some(modem) = &patch.modem {
        merge_modem(&mut config.modem, modem);
    }
    if let Some(probes) = &patch.probes
        && let Some(sites) = &probes.sites
    {
        config.probes.sites.clone_from(sites);
    }
    let socket = patch
        .control
        .as_ref()
        .and_then(|control| control.socket_path.as_ref());
    if let Some(socket) = socket {
        let Some(text) = socket.to_str() else {
            return Err(PatchError::named(
                "control.socket_path",
                "must be valid UTF-8",
            ));
        };
        config.control.socket_path = PathBuf::from(text);
    }
    config.validate().map_err(PatchError::from_validation)?;
    let pacing_changed = config.daemon.api_min_interval_ms != current.daemon.api_min_interval_ms;
    Ok(ConfigUpdate {
        config,
        restart_required: socket.is_some() || pacing_changed,
    })
}

/// Return the dotted names of the fields that one update changed.
///
/// The names only, never a value: `PUT /v1/config` logs them so an operator can
/// see what moved without any value reaching the log.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "the list names every schema key in one place, so it cannot drift from the struct"
)]
pub(crate) fn changed_fields(current: &DaemonConfig, updated: &DaemonConfig) -> Vec<&'static str> {
    let changes = [
        (
            FIELD_INTERVAL,
            current.daemon.interval_secs != updated.daemon.interval_secs,
        ),
        (
            FIELD_API_MIN_INTERVAL,
            current.daemon.api_min_interval_ms != updated.daemon.api_min_interval_ms,
        ),
        (
            FIELD_PROBE_TIMEOUT,
            current.daemon.probe_timeout_secs != updated.daemon.probe_timeout_secs,
        ),
        (
            FIELD_THRESHOLD,
            current.daemon.failure_threshold != updated.daemon.failure_threshold,
        ),
        (
            FIELD_COOLDOWN,
            current.daemon.reboot_cooldown_secs != updated.daemon.reboot_cooldown_secs,
        ),
        (
            FIELD_STUCK_COOLDOWN,
            current.daemon.stuck_modem_cooldown_secs != updated.daemon.stuck_modem_cooldown_secs,
        ),
        (
            FIELD_CAP,
            current.daemon.max_reboots_per_run != updated.daemon.max_reboots_per_run,
        ),
        (
            FIELD_SCHEDULED,
            current.daemon.scheduled_reboot_secs != updated.daemon.scheduled_reboot_secs,
        ),
        (
            FIELD_SCHEDULED_WEEKDAY,
            current.daemon.scheduled_reboot_weekday != updated.daemon.scheduled_reboot_weekday,
        ),
        (
            FIELD_SCHEDULED_TIME,
            current.daemon.scheduled_reboot_time != updated.daemon.scheduled_reboot_time,
        ),
        (
            FIELD_INTERFACE,
            current.daemon.interface != updated.daemon.interface,
        ),
        (FIELD_HOST, current.modem.host != updated.modem.host),
        (FIELD_PORT, current.modem.port != updated.modem.port),
        (FIELD_USER, current.modem.user != updated.modem.user),
        (FIELD_SITES, current.probes.sites != updated.probes.sites),
        (
            FIELD_SOCKET,
            current.control.socket_path != updated.control.socket_path,
        ),
    ];
    changes
        .iter()
        .filter_map(|&(field, changed)| changed.then_some(field))
        .collect()
}

/// Apply the `Some` fields of one `[daemon]` patch.
fn merge_daemon(target: &mut DaemonSection, patch: &DaemonPatch) {
    if let Some(value) = patch.interval_secs {
        target.interval_secs = value;
    }
    if let Some(value) = patch.api_min_interval_ms {
        target.api_min_interval_ms = value;
    }
    if let Some(value) = patch.probe_timeout_secs {
        target.probe_timeout_secs = value;
    }
    if let Some(value) = patch.failure_threshold {
        target.failure_threshold = value;
    }
    if let Some(value) = patch.reboot_cooldown_secs {
        target.reboot_cooldown_secs = value;
    }
    if let Some(value) = patch.stuck_modem_cooldown_secs {
        target.stuck_modem_cooldown_secs = value;
    }
    if let Some(value) = patch.max_reboots_per_run {
        target.max_reboots_per_run = value;
    }
    if let Some(value) = patch.scheduled_reboot_secs {
        target.scheduled_reboot_secs = value;
    }
    if let Some(value) = &patch.scheduled_reboot_weekday {
        target.scheduled_reboot_weekday.clone_from(value);
    }
    if let Some(value) = &patch.scheduled_reboot_time {
        target.scheduled_reboot_time.clone_from(value);
    }
    if let Some(value) = &patch.interface {
        target.interface.clone_from(value);
    }
}

/// Apply the `Some` fields of one `[modem]` patch.
fn merge_modem(target: &mut ModemSection, patch: &ModemPatch) {
    if let Some(value) = &patch.host {
        target.host.clone_from(value);
    }
    if let Some(value) = patch.port {
        target.port = value;
    }
    if let Some(value) = &patch.user {
        target.user.clone_from(value);
    }
}

/// Write one configuration atomically through the canonical template.
///
/// The template is written to a fresh file in the same directory, flushed,
/// given mode 0644 and then renamed over the target, so a reader sees either
/// the old file or the complete new one. A missing parent is created 0700, so
/// a PUT works after a start on the built-in defaults. The canonical comments
/// replace any operator comments (`DESIGN.md` §11.2).
///
/// # Errors
///
/// Return [`PersistError`] when the parent, the temporary file or the rename
/// fails.
pub(crate) fn persist(path: &Path, config: &DaemonConfig) -> Result<(), PersistError> {
    let body = template(config);
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.exists() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .map_err(|error| PersistError::new(parent, &error))?;
    }
    let name = path.file_name().map_or_else(
        || "daemon.toml".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let temp = write_temp(parent, &name, &body)?;
    if let Err(error) = fs::rename(&temp, path) {
        remove_best_effort(&temp);
        return Err(PersistError::new(path, &error));
    }
    Ok(())
}

/// Write one temporary file in `parent`, retrying a name collision.
fn write_temp(parent: &Path, name: &str, body: &str) -> Result<PathBuf, PersistError> {
    for _attempt in 0..8 {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{name}.{}.{sequence}.tmp", std::process::id()));
        match write_one(&candidate, body) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => {
                remove_best_effort(&candidate);
                return Err(PersistError::new(&candidate, &error));
            }
        }
    }
    Err(PersistError::new(
        parent,
        &std::io::Error::new(ErrorKind::AlreadyExists, "too many temporary files"),
    ))
}

/// Write one file with mode 0644 and flush it to disk.
fn write_one(path: &Path, body: &str) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(path)?;
    file.write_all(body.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::set_permissions(path, fs::Permissions::from_mode(0o644))
}

/// Remove one temporary path and ignore a failure, because the caller reports
/// another error.
fn remove_best_effort(path: &Path) {
    if let Err(error) = fs::remove_file(path) {
        tracing::debug!(%error, "cannot remove a temporary configuration file");
    }
}

/// Count the temporary files this process created, so two writes do not collide.
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Load the password from the environment, then from an env file.
///
/// # Errors
///
/// Return [`SecretError::Missing`] when no source holds a password,
/// [`SecretError::LooseEnvFile`] when the env file grants group or other
/// access, and [`SecretError::ReadEnvFile`] when an env file cannot be read. A
/// missing default env file is not an error.
pub fn load_secret(
    env: &dyn Fn(&str) -> Option<String>,
    env_file: Option<&Path>,
) -> Result<SecretString, SecretError> {
    if let Some(value) = first_env_secret(env) {
        return Ok(SecretString::from(value));
    }
    let explicit = env_file.is_some();
    let path = if let Some(path) = env_file {
        path.to_path_buf()
    } else {
        let Some(path) = default_env_file(env) else {
            return Err(SecretError::Missing);
        };
        path
    };
    require_private_env_file(&path)?;
    match fs::read_to_string(&path) {
        Ok(text) => {
            let values: HashMap<String, String> =
                dotenvy::from_read_iter(text.as_bytes()).flatten().collect();
            first_file_secret(&values).map_or_else(
                || Err(SecretError::Missing),
                |value| Ok(SecretString::from(value)),
            )
        }
        Err(error) if error.kind() == ErrorKind::NotFound && !explicit => Err(SecretError::Missing),
        Err(error) => Err(SecretError::ReadEnvFile {
            path,
            message: error.to_string(),
        }),
    }
}

/// Return the first non-empty password in the environment.
fn first_env_secret(env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    [PASSWORD_ENV, PASSWORD_ENV_FALLBACK]
        .iter()
        .find_map(|key| env(key).filter(|value| !value.is_empty()))
}

/// Return the first non-empty password in one env file.
fn first_file_secret(values: &HashMap<String, String>) -> Option<String> {
    [PASSWORD_ENV, PASSWORD_ENV_FALLBACK]
        .iter()
        .find_map(|key| values.get(*key).filter(|value| !value.is_empty()).cloned())
}

/// Return an error when the env file grants group or other access.
///
/// A missing file is accepted so the caller can report a missing secret. A
/// path that is not a regular file is left to the read, which reports the
/// directory or other error. The check matches the cache-key rule: one loose
/// file could expose the password to another local user.
fn require_private_env_file(path: &Path) -> Result<(), SecretError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(SecretError::ReadEnvFile {
                path: path.to_path_buf(),
                message: error.to_string(),
            });
        }
    };
    if !metadata.is_file() {
        return Ok(());
    }
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(SecretError::LooseEnvFile {
            path: path.to_path_buf(),
        });
    }
    Ok(())
}

/// Write a commented template with the defaults and an empty `modem.host`.
///
/// # Errors
///
/// Return [`InitError::AlreadyExists`] when the file exists and `force` is
/// false, and [`InitError::Write`] when a directory or the file cannot be
/// written.
pub fn init_config(path: &Path, force: bool) -> Result<(), InitError> {
    create_parent(path)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).mode(0o644);
    if force {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    let mut file = options
        .open(path)
        .map_err(|error| open_error(path, force, &error))?;
    file.write_all(template(&DaemonConfig::default()).as_bytes())
        .map_err(|error| InitError::Write {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    drop(file);
    // A create and an existing-file truncate both defer to the process umask,
    // and `--force` keeps the old mode. Set 0644 explicitly so init is
    // deterministic.
    fs::set_permissions(path, fs::Permissions::from_mode(0o644)).map_err(|error| InitError::Write {
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}

/// Create the parent directory with mode 0700 when it is absent.
fn create_parent(path: &Path) -> Result<(), InitError> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    if parent.as_os_str().is_empty() {
        return Ok(());
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder.create(parent).map_err(|error| InitError::Write {
        path: parent.to_path_buf(),
        message: error.to_string(),
    })
}

/// Map an open failure to the typed error.
fn open_error(path: &Path, force: bool, error: &std::io::Error) -> InitError {
    if !force && error.kind() == ErrorKind::AlreadyExists {
        InitError::AlreadyExists {
            path: path.to_path_buf(),
        }
    } else {
        InitError::Write {
            path: path.to_path_buf(),
            message: error.to_string(),
        }
    }
}

/// Render the `sites` array body of one template.
fn sites_list(sites: &[String]) -> String {
    sites
        .iter()
        .map(|site| format!("  {},", toml_string(site)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Set the comment header of the written template.
const TEMPLATE_HEADER: &str = "# sagemcom-daemon configuration. Edit modem.host before you start the daemon.\n\
# The password is not stored here. Set SAGEMCOM_PASSWORD or SAGEMCOM_PW, or add it to\n\
# ~/.config/sagemcom/.env (mode 0600), or pass --env-file.\n";

/// Render the weekly schedule lines of one template.
fn weekly_schedule_lines(daemon: &DaemonSection) -> String {
    format!(
        "# Reboot weekly on this weekday and time instead of the N-second timer.\n\
         # Set both keys or leave both empty. Weekday is mon..sun or a full English name; time is HH:MM.\n\
         scheduled_reboot_weekday = {weekday}\n\
         scheduled_reboot_time = {time}\n",
        weekday = toml_string(&daemon.scheduled_reboot_weekday),
        time = toml_string(&daemon.scheduled_reboot_time),
    )
}

/// Render the commented template for one configuration.
#[expect(
    clippy::too_many_lines,
    reason = "the template is one block of literal text, so splitting it would obscure the output"
)]
pub(crate) fn template(config: &DaemonConfig) -> String {
    let daemon = &config.daemon;
    format!(
        "{TEMPLATE_HEADER}\n\
         [daemon]\n\
         # Run one check every interval_secs seconds.\n\
         interval_secs = {interval}\n\
         # Space each modem API request by at least this many milliseconds; 0 disables the limit.\n\
         api_min_interval_ms = {api_min_interval}\n\
         # Give each probe this many seconds before it fails.\n\
         probe_timeout_secs = {timeout}\n\
         # Count this many failed cycles in a row before a reboot.\n\
         failure_threshold = {threshold}\n\
         # Wait this many seconds after a reboot. Zero disables the cooldown.\n\
         reboot_cooldown_secs = {cooldown}\n\
         # Wait this many seconds before retrying a stuck modem API; 0 disables the quarantine.\n\
         stuck_modem_cooldown_secs = {stuck_cooldown}\n\
         # Refuse more than this many reboots in one daemon run; the rolling 24 h window resets on restart.\n\
         max_reboots_per_run = {cap}\n\
         # Reboot the modem every N seconds; the timer is checked once per cycle,\n\
         # so the effective cadence is max(interval_secs, N). 0 disables it.\n\
         scheduled_reboot_secs = {scheduled}\n\
         {weekly}\
         # Use \"auto\" to pick the first usable interface, or name one.\n\
         interface = {interface}\n\
         \n\
         [modem]\n\
         # Set this to the modem address, for example \"192.168.1.1\".\n\
         host = {host}\n\
         port = {port}\n\
         user = {user}\n\
         \n\
         [probes]\n\
         # The site step fails only when every site below fails.\n\
         sites = [\n{sites}\n]\n\
         \n\
         [control]\n\
         socket_path = {socket}\n",
        interval = daemon.interval_secs,
        api_min_interval = daemon.api_min_interval_ms,
        timeout = daemon.probe_timeout_secs,
        threshold = daemon.failure_threshold,
        cooldown = daemon.reboot_cooldown_secs,
        stuck_cooldown = daemon.stuck_modem_cooldown_secs,
        cap = daemon.max_reboots_per_run,
        scheduled = daemon.scheduled_reboot_secs,
        weekly = weekly_schedule_lines(daemon),
        interface = toml_string(&daemon.interface),
        host = toml_string(&config.modem.host),
        port = config.modem.port,
        user = toml_string(&config.modem.user),
        sites = sites_list(&config.probes.sites),
        socket = toml_string(&config.control.socket_path.to_string_lossy()),
    )
}

/// Encode one string as a TOML basic string.
fn toml_string(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len() + 2);
    encoded.push('"');
    for character in value.chars() {
        match character {
            '"' => encoded.push_str("\\\""),
            '\\' => encoded.push_str("\\\\"),
            '\n' => encoded.push_str("\\n"),
            '\r' => encoded.push_str("\\r"),
            '\t' => encoded.push_str("\\t"),
            control if control.is_control() => push_unicode_escape(&mut encoded, control),
            other => encoded.push(other),
        }
    }
    encoded.push('"');
    encoded
}

/// Append one `\uXXXX` escape in upper-case hexadecimal.
fn push_unicode_escape(encoded: &mut String, value: char) {
    encoded.push_str("\\u");
    let code = u32::from(value);
    for shift in [12_u32, 8, 4, 0] {
        let digit = (code >> shift) & 0xF;
        let character = char::from_digit(digit, 16).unwrap_or('0');
        encoded.push(character.to_ascii_uppercase());
    }
}

#[cfg(test)]
mod tests;

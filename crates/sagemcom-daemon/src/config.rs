// SPDX-License-Identifier: MIT

//! Load, validate and write `daemon.toml`, and load the password.
//!
//! `daemon.toml` is strict: an unknown key is rejected so a typo cannot be
//! ignored silently (`DESIGN.md` §10.1). The password is not a field. It comes
//! from `SAGEMCOM_PASSWORD`, `SAGEMCOM_PW`, or a `.env` file, and the secret
//! type always redacts it in `Debug` output.

use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use secrecy::SecretString;
use serde::Deserialize;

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
/// Set the default reboot cap for one daemon lifetime (`DESIGN.md` §10.1).
pub const DEFAULT_MAX_REBOOTS_PER_DAY: i64 = 12;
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

/// Set the socket path used when the platform gives no private directory.
///
/// The runbook tells the operator to set `control.socket_path` when neither
/// `XDG_RUNTIME_DIR` nor `HOME` is set, because a world-writable parent is
/// rejected.
const FALLBACK_SOCKET_PATH: &str = "/tmp/sagemcom-daemon.sock";

const FIELD_INTERVAL: &str = "daemon.interval_secs";
const FIELD_PROBE_TIMEOUT: &str = "daemon.probe_timeout_secs";
const FIELD_THRESHOLD: &str = "daemon.failure_threshold";
const FIELD_COOLDOWN: &str = "daemon.reboot_cooldown_secs";
const FIELD_CAP: &str = "daemon.max_reboots_per_day";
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
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DaemonSection {
    /// Set the seconds between two checks.
    pub interval_secs: i64,
    /// Set the seconds a probe may take before it fails.
    pub probe_timeout_secs: i64,
    /// Set the consecutive failed cycles that trigger a reboot.
    pub failure_threshold: i64,
    /// Set the seconds after a reboot that suppress another one.
    pub reboot_cooldown_secs: i64,
    /// Set the reboot cap for one daemon lifetime.
    pub max_reboots_per_day: i64,
    /// Set `"auto"` or one interface name.
    pub interface: String,
}

/// Hold the `[modem]` table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProbesSection {
    /// Set the probe site URLs; the site step fails only when every one fails.
    pub sites: Vec<String>,
}

/// Hold the `[control]` table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ControlSection {
    /// Set the control socket path.
    pub socket_path: PathBuf,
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
            probe_timeout_secs: DEFAULT_PROBE_TIMEOUT_SECS,
            failure_threshold: DEFAULT_FAILURE_THRESHOLD,
            reboot_cooldown_secs: DEFAULT_REBOOT_COOLDOWN_SECS,
            max_reboots_per_day: DEFAULT_MAX_REBOOTS_PER_DAY,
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
fn home_path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

#[cfg(target_os = "macos")]
const fn current_platform() -> Platform {
    Platform::MacOs
}

#[cfg(not(target_os = "macos"))]
const fn current_platform() -> Platform {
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
        require_positive(FIELD_INTERVAL, self.interval_secs)?;
        require_positive(FIELD_PROBE_TIMEOUT, self.probe_timeout_secs)?;
        require_positive(FIELD_THRESHOLD, self.failure_threshold)?;
        require_non_negative(FIELD_COOLDOWN, self.reboot_cooldown_secs)?;
        require_positive(FIELD_CAP, self.max_reboots_per_day)?;
        self.validate_interface()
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

fn require_positive(field: &'static str, value: i64) -> Result<(), ConfigError> {
    if value > 0 {
        return Ok(());
    }
    Err(invalid(field, "must be greater than 0"))
}

fn require_non_negative(field: &'static str, value: i64) -> Result<(), ConfigError> {
    if value >= 0 {
        return Ok(());
    }
    Err(invalid(field, "must be greater than or equal to 0"))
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
/// The owner check runs at bind time too (`DESIGN.md` §11.1).
fn validate_socket_path(path: &Path) -> Result<(), ConfigError> {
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
    options.write(true);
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
    Ok(())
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

/// Render the commented template for one configuration.
fn template(config: &DaemonConfig) -> String {
    let daemon = &config.daemon;
    let modem = &config.modem;
    let control = &config.control;
    let sites = sites_list(&config.probes.sites);
    format!(
        "{TEMPLATE_HEADER}\n\
         [daemon]\n\
         # Run one check every interval_secs seconds.\n\
         interval_secs = {interval}\n\
         # Give each probe this many seconds before it fails.\n\
         probe_timeout_secs = {timeout}\n\
         # Count this many failed cycles in a row before a reboot.\n\
         failure_threshold = {threshold}\n\
         # Wait this many seconds after a reboot. Zero disables the cooldown.\n\
         reboot_cooldown_secs = {cooldown}\n\
         # Refuse more than this many reboots in one daemon lifetime.\n\
         max_reboots_per_day = {cap}\n\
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
        timeout = daemon.probe_timeout_secs,
        threshold = daemon.failure_threshold,
        cooldown = daemon.reboot_cooldown_secs,
        cap = daemon.max_reboots_per_day,
        interface = toml_string(&daemon.interface),
        host = toml_string(&modem.host),
        port = modem.port,
        user = toml_string(&modem.user),
        sites = sites,
        socket = toml_string(&control.socket_path.to_string_lossy()),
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

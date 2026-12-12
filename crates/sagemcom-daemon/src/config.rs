// SPDX-License-Identifier: MIT

//! Resolve and load the one `config.toml` that the daemon reads.
//!
//! The daemon owns no configuration schema. The path is `--config`, then
//! `$XDG_CONFIG_HOME/sagemcom/config.toml`, then
//! `$HOME/.config/sagemcom/config.toml`. The file must be a private regular
//! file, parse with [`sagemcom_config::load::parse`] and pass
//! [`sagemcom_config::validate::validate`]. The module never writes the file.

use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sagemcom_config::paths::{Platform, default_socket_path};
use sagemcom_config::template::FILE_NAME;
use sagemcom_config::{Config, ParseError, ValidationError, load, validate};
use secrecy::SecretString;

/// Set the directory name under the XDG or home configuration root.
const CONFIG_DIRECTORY: &str = "sagemcom";
/// Set the home-relative configuration directory.
const HOME_CONFIG_DIRECTORY: &str = ".config";
/// Set the permission bits that the configuration file must not grant.
const GROUP_AND_OTHER: u32 = 0o077;
/// Set the dotted key that names the login password.
const PASSWORD_KEY: &str = "modem.password";
/// Select the automatic network interface.
pub const AUTO_INTERFACE: &str = "auto";

/// Hold one loaded configuration and the inputs that the daemon starts with.
pub struct Prepared {
    /// Hold the file that supplied the configuration.
    pub path: PathBuf,
    /// Hold the validated configuration.
    pub config: Config,
    /// Hold the password that the modem login uses.
    pub password: SecretString,
    /// Set the platform that fixes the default paths.
    pub platform: Platform,
}

impl fmt::Debug for Prepared {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Prepared")
            .field("path", &self.path)
            .field("config", &self.config)
            .field("password", &"***")
            .field("platform", &self.platform)
            .finish()
    }
}

/// Report a configuration that cannot be resolved, read, parsed or validated.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// Report that no path can be resolved.
    #[error(
        "cannot resolve the configuration path: set --config <path>, or set HOME so that \
         $HOME/.config/{CONFIG_DIRECTORY}/{FILE_NAME} names the file"
    )]
    Path,
    /// Report a configuration file that does not exist.
    #[error(
        "cannot read {path}: the file does not exist; run `sagemcom config set modem.host <host>` \
         to create it"
    )]
    Missing {
        /// Set the configuration path.
        path: PathBuf,
    },
    /// Report a path that is not a regular file.
    #[error("configuration path {path} is not a regular file; set --config to a {FILE_NAME} file")]
    NotAFile {
        /// Set the configuration path.
        path: PathBuf,
    },
    /// Report a file that grants group or other access.
    #[error(
        "configuration file {path} grants group or other access (mode {mode:03o}); run \
         `chmod 600 {path}`"
    )]
    Loose {
        /// Set the configuration path.
        path: PathBuf,
        /// Set the rejected mode.
        mode: u32,
    },
    /// Report an empty socket path with no platform default.
    #[error(
        "control.socket_path is empty and no platform default exists; run \
         `sagemcom config set control.socket_path <path>`"
    )]
    SocketPath,
    /// Report a file that cannot be read.
    #[error("cannot read {path}: {message}")]
    Read {
        /// Set the configuration path.
        path: PathBuf,
        /// Set the operating-system message.
        message: String,
    },
    /// Report a document that does not parse.
    #[error("invalid configuration {path}: {message}")]
    Parse {
        /// Set the configuration path.
        path: PathBuf,
        /// Set the parser message and the operator fix.
        message: String,
    },
    /// Report a document that fails a validation rule.
    #[error("invalid configuration {path}: {message}")]
    Validate {
        /// Set the configuration path.
        path: PathBuf,
        /// Set the validation message and the operator fix.
        message: String,
    },
}

/// Read one process environment value.
///
/// This is the only place in the daemon that reads the process environment, so
/// a unit test passes its own lookup function instead.
#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "the config module is the one reader of the process environment"
)]
pub fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Return the home directory when the environment supplies one.
pub(crate) fn home_path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// Return the config path from `$XDG_CONFIG_HOME`, or from `$HOME`.
///
/// The value is `$XDG_CONFIG_HOME/sagemcom/config.toml` when the variable is
/// set and not empty, else `$HOME/.config/sagemcom/config.toml`. The function
/// returns `None` when neither variable supplies a root.
#[must_use]
pub fn default_config_path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(root) = env("XDG_CONFIG_HOME").filter(|directory| !directory.is_empty()) {
        return Some(Path::new(&root).join(CONFIG_DIRECTORY).join(FILE_NAME));
    }
    home_path(env).map(|home| {
        home.join(HOME_CONFIG_DIRECTORY)
            .join(CONFIG_DIRECTORY)
            .join(FILE_NAME)
    })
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

/// Resolve, read, parse and validate the daemon configuration.
///
/// # Errors
///
/// Return [`ConfigError::Path`] when no path can be resolved, and the read,
/// parse or validation error that the file reports.
pub fn prepare(
    flag: Option<&Path>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Prepared, ConfigError> {
    let path = resolve_config_path(flag, env).ok_or(ConfigError::Path)?;
    let config = reload_config(&path, env)?;
    let password = SecretString::from(config.modem.password.expose().to_owned());
    Ok(Prepared {
        path,
        config,
        password,
        platform: Platform::current(),
    })
}

/// Resolve the control socket path from the configuration and the platform.
///
/// A non-empty `control.socket_path` wins. An empty value falls back to the
/// platform default under `HOME` or `XDG_RUNTIME_DIR`.
///
/// # Errors
///
/// Return [`ConfigError::SocketPath`] when the value is empty and no platform
/// default supplies a socket path.
pub fn resolve_socket_path(
    config: &Config,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf, ConfigError> {
    if !config.control.socket_path.is_empty() {
        return Ok(PathBuf::from(&config.control.socket_path));
    }
    let runtime = env("XDG_RUNTIME_DIR");
    default_socket_path(
        Platform::current(),
        home_path(env).as_deref(),
        runtime.as_deref(),
    )
    .ok_or(ConfigError::SocketPath)
}

/// Read, parse, validate and resolve one configuration file for a live run.
///
/// The socket path is resolved to a concrete value, so the live configuration
/// and the `GET /v1/config` view name the file that the daemon binds.
///
/// # Errors
///
/// Return the error of [`load_config`], or [`ConfigError::SocketPath`] when an
/// empty socket path has no platform default.
pub fn reload_config(
    path: &Path,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Config, ConfigError> {
    let mut config = load_config(path)?;
    config.control.socket_path = resolve_socket_path(&config, env)?
        .to_string_lossy()
        .into_owned();
    Ok(config)
}

/// Return the fields whose change needs a daemon restart.
///
/// The modem client, the connection settings, the control socket and the log
/// sink are built at startup. Every other change applies live because the loop
/// re-reads the configuration each cycle.
#[must_use]
pub fn restart_required(previous: &Config, updated: &Config) -> Vec<&'static str> {
    let mut fields = Vec::new();
    push_modem(&mut fields, previous, updated);
    push_connection(&mut fields, previous, updated);
    push_control(&mut fields, previous, updated);
    push_logging(&mut fields, previous, updated);
    fields
}

/// Add the modem fields that changed.
fn push_modem(fields: &mut Vec<&'static str>, previous: &Config, updated: &Config) {
    push_if(
        fields,
        "modem.host",
        previous.modem.host != updated.modem.host,
    );
    push_if(
        fields,
        "modem.port",
        previous.modem.port != updated.modem.port,
    );
    push_if(
        fields,
        "modem.user",
        previous.modem.user != updated.modem.user,
    );
    push_if(
        fields,
        "modem.password",
        previous.modem.password != updated.modem.password,
    );
    push_if(
        fields,
        "modem.protocol",
        previous.modem.protocol != updated.modem.protocol,
    );
}

/// Add the connection fields that changed.
fn push_connection(fields: &mut Vec<&'static str>, previous: &Config, updated: &Config) {
    push_if(
        fields,
        "connection.timeout_secs",
        previous.connection.timeout_secs.to_bits() != updated.connection.timeout_secs.to_bits(),
    );
    push_if(
        fields,
        "connection.min_request_interval_ms",
        previous.connection.min_request_interval_ms != updated.connection.min_request_interval_ms,
    );
    push_if(
        fields,
        "connection.ca_cert",
        previous.connection.ca_cert != updated.connection.ca_cert,
    );
    push_if(
        fields,
        "connection.verify_tls",
        previous.connection.verify_tls != updated.connection.verify_tls,
    );
    push_if(
        fields,
        "connection.saltrouter_compat",
        previous.connection.saltrouter_compat != updated.connection.saltrouter_compat,
    );
}

/// Add the control field that changed.
fn push_control(fields: &mut Vec<&'static str>, previous: &Config, updated: &Config) {
    push_if(
        fields,
        "control.socket_path",
        previous.control.socket_path != updated.control.socket_path,
    );
}

/// Add the logging fields that changed.
fn push_logging(fields: &mut Vec<&'static str>, previous: &Config, updated: &Config) {
    push_if(
        fields,
        "logging.file",
        previous.logging.file != updated.logging.file,
    );
    push_if(
        fields,
        "logging.filter",
        previous.logging.filter != updated.logging.filter,
    );
    push_if(
        fields,
        "logging.max_bytes",
        previous.logging.max_bytes != updated.logging.max_bytes,
    );
    push_if(
        fields,
        "logging.max_files",
        previous.logging.max_files != updated.logging.max_files,
    );
}

/// Push one field name when its value changed.
fn push_if(fields: &mut Vec<&'static str>, name: &'static str, changed: bool) {
    if changed {
        fields.push(name);
    }
}

/// Read, parse and validate one configuration file.
///
/// # Errors
///
/// Return [`ConfigError::Missing`] when the file is absent,
/// [`ConfigError::NotAFile`] when the path is not a regular file,
/// [`ConfigError::Loose`] when it grants group or other access,
/// [`ConfigError::Read`] when it cannot be read, [`ConfigError::Parse`] when it
/// does not parse, and [`ConfigError::Validate`] when it fails a rule.
pub fn load_config(path: &Path) -> Result<Config, ConfigError> {
    let text = read_source(path)?;
    let config = load::parse(&text).map_err(|error| ConfigError::Parse {
        path: path.to_path_buf(),
        message: parse_message(&error),
    })?;
    validate::validate(&config).map_err(|error| ConfigError::Validate {
        path: path.to_path_buf(),
        message: validation_message(&error),
    })?;
    Ok(config)
}

/// Read one private regular file.
fn read_source(path: &Path) -> Result<String, ConfigError> {
    let metadata = fs::metadata(path).map_err(|error| metadata_error(path, &error))?;
    if !metadata.is_file() {
        return Err(ConfigError::NotAFile {
            path: path.to_path_buf(),
        });
    }
    ensure_private(path, &metadata)?;
    fs::read_to_string(path).map_err(|error| ConfigError::Read {
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}

/// Return the error of a metadata lookup, naming a missing file.
fn metadata_error(path: &Path, error: &std::io::Error) -> ConfigError {
    if error.kind() == ErrorKind::NotFound {
        return ConfigError::Missing {
            path: path.to_path_buf(),
        };
    }
    ConfigError::Read {
        path: path.to_path_buf(),
        message: error.to_string(),
    }
}

/// Reject a configuration file that a group or other user can access.
fn ensure_private(path: &Path, metadata: &fs::Metadata) -> Result<(), ConfigError> {
    let mode = metadata.permissions().mode() & 0o777;
    if mode & GROUP_AND_OTHER == 0 {
        return Ok(());
    }
    Err(ConfigError::Loose {
        path: path.to_path_buf(),
        mode,
    })
}

/// Format one parse error with the operator fix.
fn parse_message(error: &ParseError) -> String {
    match error {
        ParseError::MissingKey { key } | ParseError::Field { key, .. } => {
            format!("{error}; run `sagemcom config set {key} <value>`")
        }
        ParseError::UnknownSection { key } => {
            format!("{error}; remove the unknown section `{key}`")
        }
        ParseError::Syntax { .. } | ParseError::UnsupportedVersion { .. } => error.to_string(),
    }
}

/// Format one validation error with the operator fix.
fn validation_message(error: &ValidationError) -> String {
    if let ValidationError::Required { key } = error {
        let value = if *key == PASSWORD_KEY {
            "--stdin"
        } else {
            "<value>"
        };
        return format!("required key `{key}` is empty; run `sagemcom config set {key} {value}`");
    }
    validation_key(error).map_or_else(
        || error.to_string(),
        |key| format!("{error}; run `sagemcom config set {key} <value>`"),
    )
}

/// Return the dotted key that one validation error names.
fn validation_key(error: &ValidationError) -> Option<&'static str> {
    match error {
        ValidationError::Required { key }
        | ValidationError::Range { key, .. }
        | ValidationError::Timeout { key, .. }
        | ValidationError::SiteCount { key, .. }
        | ValidationError::SiteTooLong { key, .. }
        | ValidationError::SiteUrl { key, .. }
        | ValidationError::WeeklyPairIncomplete { key, .. }
        | ValidationError::WeeklyPairConflict { key }
        | ValidationError::Timezone { key, .. }
        | ValidationError::Interface { key, .. } => Some(key),
        ValidationError::SocketParentMode { .. } | ValidationError::SocketParentRead { .. } => None,
    }
}

#[cfg(test)]
mod tests;

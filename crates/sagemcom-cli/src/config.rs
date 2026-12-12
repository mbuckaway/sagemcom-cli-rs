// SPDX-License-Identifier: MIT

//! Resolve the one `config.toml` that every run reads.
//!
//! The path is `--config`, then `$XDG_CONFIG_HOME/sagemcom/config.toml`, then
//! `$HOME/.config/sagemcom/config.toml`. The file must be a private regular
//! file, parse with [`sagemcom_config::load::parse`] and pass
//! [`sagemcom_config::validate::validate`]. Only then do the three surviving
//! flags override the modem host, user and password for this run. The module
//! never writes the file.

use std::fmt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sagemcom_config::{
    Config, HiddenString, ParseError, ValidationError, load, template, validate,
};

use crate::cli::{CliError, Format};

/// Set the directory name under the XDG or home configuration root.
const CONFIG_DIRECTORY: &str = "sagemcom";
/// Set the home-relative configuration directory.
const HOME_CONFIG_DIRECTORY: &str = ".config";
/// Set the permission bits that the configuration file must not grant.
const GROUP_AND_OTHER: u32 = 0o077;
/// Set the dotted key that names the login password.
const PASSWORD_KEY: &str = "modem.password";

/// Hold one loaded configuration and the path it came from.
pub struct ResolvedConfig {
    /// Hold the validated configuration.
    pub config: Config,
    /// Set the file that supplied the configuration.
    pub path: PathBuf,
}

impl fmt::Debug for ResolvedConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ResolvedConfig")
            .field("config", &self.config)
            .field("path", &self.path)
            .finish()
    }
}

/// Hold the values that came from the command line.
#[derive(Default, Clone, PartialEq, Eq)]
pub struct ConfigFlags {
    /// Set the `--config` path.
    pub config: Option<PathBuf>,
    /// Set the `--host` value.
    pub host: Option<String>,
    /// Set the `--user` value.
    pub user: Option<String>,
    /// Set the `--password` value.
    pub password: Option<String>,
    /// Set the `--output` format for this run.
    pub output: Option<Format>,
}

impl fmt::Debug for ConfigFlags {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ConfigFlags")
            .field("config", &self.config)
            .field("host", &self.host)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_value| "***"))
            .field("output", &self.output)
            .finish()
    }
}

/// Load one configuration and apply the flags of this run.
///
/// # Errors
///
/// Return [`CliError::Config`] when the path cannot be resolved, the file is
/// missing, unreadable, not a regular file, grants group or other access, does
/// not parse, or does not validate. Return [`CliError::Usage`] when `--host`
/// carries an invalid scheme or port.
pub fn resolve(
    flags: &ConfigFlags,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<ResolvedConfig, CliError> {
    let path = resolve_path(flags.config.as_deref(), env)?;
    let mut config = load_config(&path)?;
    apply_flags(&mut config, flags)?;
    Ok(ResolvedConfig { config, path })
}

/// Read one environment variable.
///
/// This is the only function in the CLI that reads the environment, as the
/// workspace `clippy.toml` asks.
#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "the config module is the single environment reader"
)]
pub(crate) fn env_var(key: &str) -> Option<String> {
    std::env::var_os(key).and_then(|value| value.into_string().ok())
}

/// Resolve the configuration path from the flag and the environment.
pub(crate) fn resolve_path(
    explicit: Option<&Path>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf, CliError> {
    if let Some(path) = explicit {
        return Ok(path.to_path_buf());
    }
    if let Some(root) = env("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        return Ok(Path::new(&root)
            .join(CONFIG_DIRECTORY)
            .join(template::FILE_NAME));
    }
    let home = env("HOME").filter(|value| !value.is_empty());
    home.map(|home| {
        Path::new(&home)
            .join(HOME_CONFIG_DIRECTORY)
            .join(CONFIG_DIRECTORY)
            .join(template::FILE_NAME)
    })
    .ok_or_else(|| {
        CliError::Config(format!(
            "cannot resolve the configuration path: set --config <path>, or set HOME so that \
             $HOME/.config/{CONFIG_DIRECTORY}/{} names the file",
            template::FILE_NAME
        ))
    })
}

/// Read and parse one configuration file without validating its values.
pub(crate) fn read_config(path: &Path) -> Result<Config, CliError> {
    let text = read_source(path)?;
    load::parse(&text).map_err(|error| CliError::Config(parse_message(path, &error)))
}

/// Read, parse and validate one configuration file.
pub(crate) fn load_config(path: &Path) -> Result<Config, CliError> {
    let config = read_config(path)?;
    validate::validate(&config)
        .map_err(|error| CliError::Config(validation_message(path, &error)))?;
    Ok(config)
}

/// Read one private regular file.
fn read_source(path: &Path) -> Result<String, CliError> {
    let metadata = std::fs::metadata(path).map_err(|error| read_error(path, &error))?;
    if !metadata.is_file() {
        return Err(CliError::Config(format!(
            "configuration path {} is not a regular file; set --config to a {} file",
            path.display(),
            template::FILE_NAME
        )));
    }
    ensure_private(path, &metadata)?;
    std::fs::read_to_string(path)
        .map_err(|error| CliError::Config(format!("cannot read {}: {error}", path.display())))
}

/// Return the configuration error for a file that cannot be opened.
fn read_error(path: &Path, error: &std::io::Error) -> CliError {
    if error.kind() == std::io::ErrorKind::NotFound {
        CliError::Config(format!(
            "cannot read {}: the file does not exist; run `sagemcom config set modem.host <host>` \
             to create it",
            path.display()
        ))
    } else {
        CliError::Config(format!("cannot read {}: {error}", path.display()))
    }
}

/// Reject a configuration file that a group or other user can read.
fn ensure_private(path: &Path, metadata: &std::fs::Metadata) -> Result<(), CliError> {
    let mode = metadata.permissions().mode() & 0o777;
    if mode & GROUP_AND_OTHER == 0 {
        return Ok(());
    }
    Err(CliError::Config(format!(
        "configuration file {} grants group or other access (mode {mode:03o}); run `chmod 600 {}`",
        path.display(),
        path.display()
    )))
}

/// Format one parse error with the file and the operator fix.
fn parse_message(path: &Path, error: &ParseError) -> String {
    match error {
        ParseError::MissingKey { key } | ParseError::Field { key, .. } => format!(
            "invalid configuration {}: {error}; run `sagemcom config set {key} <value>`",
            path.display()
        ),
        ParseError::UnknownSection { key } => format!(
            "invalid configuration {}: {error}; remove the unknown section `{key}`",
            path.display()
        ),
        ParseError::Syntax { .. } | ParseError::UnsupportedVersion { .. } => {
            format!("invalid configuration {}: {error}", path.display())
        }
    }
}

/// Format one validation error with the file and the operator fix.
fn validation_message(path: &Path, error: &ValidationError) -> String {
    if let ValidationError::Required { key } = error {
        let value = if *key == PASSWORD_KEY {
            "--stdin"
        } else {
            "<value>"
        };
        return format!(
            "invalid configuration {}: required key `{key}` is empty; run \
             `sagemcom config set {key} {value}`",
            path.display()
        );
    }
    let hint = validation_key(error).map_or_else(String::new, |key| {
        format!("; run `sagemcom config set {key} <value>`")
    });
    format!("invalid configuration {}: {error}{hint}", path.display())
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

/// Apply the flags that survive the unified configuration for this run.
fn apply_flags(config: &mut Config, flags: &ConfigFlags) -> Result<(), CliError> {
    if let Some(host) = flags.host.as_deref() {
        let parsed = parse_host(host)?;
        config.modem.host = parsed.host;
        if let Some(port) = parsed.port {
            config.modem.port = port;
        }
    }
    if let Some(user) = &flags.user {
        user.clone_into(&mut config.modem.user);
    }
    if let Some(password) = &flags.password {
        config.modem.password = HiddenString::from(password.clone());
    }
    Ok(())
}

/// Hold one parsed `--host` value.
#[derive(Debug, PartialEq, Eq)]
struct HostOverride {
    /// Set the host spelling to store in the configuration.
    host: String,
    /// Set the embedded port, when the value names one.
    port: Option<u16>,
}

/// Parse one `--host` value.
///
/// A bare host keeps its spelling, a `host:port` value splits the port, and a
/// full `http(s)://` URL keeps its scheme because the API client accepts one.
fn parse_host(value: &str) -> Result<HostOverride, CliError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(CliError::Usage("--host cannot be empty".to_owned()));
    }
    let Some((scheme, rest)) = value.split_once("://") else {
        return parse_bare_host(value);
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(CliError::Usage(format!(
            "--host scheme must be http or https: {value}"
        )));
    }
    let authority = authority(rest);
    if authority.is_empty() {
        return Err(CliError::Usage(format!("--host has no host name: {value}")));
    }
    let port = embedded_port(authority, value)?;
    Ok(HostOverride {
        host: value.trim_end_matches('/').to_owned(),
        port,
    })
}

/// Parse one bare `host` or `host:port` value.
fn parse_bare_host(value: &str) -> Result<HostOverride, CliError> {
    let Some((host, port)) = split_port(value) else {
        return Ok(HostOverride {
            host: value.to_owned(),
            port: None,
        });
    };
    let port = parse_port(port, value)?;
    Ok(HostOverride {
        host: host.to_owned(),
        port: Some(port),
    })
}

/// Return the authority of one URL rest, without its path or query.
fn authority(rest: &str) -> &str {
    rest.split(['/', '?', '#']).next().unwrap_or_default()
}

/// Return the embedded port of one authority, when it names one.
fn embedded_port(authority: &str, value: &str) -> Result<Option<u16>, CliError> {
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    split_port(authority)
        .map(|(_host, port)| parse_port(port, value))
        .transpose()
}

/// Split one authority into its host and port text, bracketed IPv6 included.
fn split_port(authority: &str) -> Option<(&str, &str)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        return Some((host, after.strip_prefix(':')?));
    }
    let (host, port) = authority.rsplit_once(':')?;
    if host.contains(':') {
        return None;
    }
    Some((host, port))
}

/// Parse one port text.
fn parse_port(port: &str, value: &str) -> Result<u16, CliError> {
    port.parse::<u16>().map_err(|_| {
        CliError::Usage(format!(
            "--host has an invalid port `{port}`; use a number from 0 to 65535: {value}"
        ))
    })
}

/// Return whether one authority already names a port.
fn authority_has_port(authority: &str) -> bool {
    split_port(authority).is_some_and(|(_host, port)| port.parse::<u16>().is_ok())
}

/// Combine the configured host and port into the API client address.
///
/// A host that already names a port keeps it. A host with an `http` or `https`
/// scheme keeps its scheme and gains the port after its authority. A bare host
/// gains `:port`, and a bare IPv6 address gains brackets.
#[must_use]
pub(crate) fn modem_address(host: &str, port: u16) -> String {
    if let Some((scheme, rest)) = host.split_once("://") {
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, suffix) = rest.split_at(end);
        if authority_has_port(authority) {
            return host.to_owned();
        }
        return format!("{scheme}://{authority}:{port}{suffix}");
    }
    if authority_has_port(host) {
        return host.to_owned();
    }
    if host.contains(':') && !host.starts_with('[') {
        return format!("[{host}]:{port}");
    }
    format!("{host}:{port}")
}

#[cfg(test)]
mod tests;

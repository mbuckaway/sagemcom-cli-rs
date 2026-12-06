// SPDX-License-Identifier: MIT

//! Resolve the CLI settings from flags, environment, `.env` and `cli.toml`.
//!
//! Precedence, highest first: flags, the real environment, `.env`, `cli.toml`,
//! then the oracle defaults (`cli.py:237-238`). The legacy `SALTROUTER_*` names
//! are read only when the matching `SAGEMCOM_*` key is absent. A `.env` value
//! never overrides a variable that is already set. `cli.toml` is a new layer
//! with no oracle row (`DESIGN.md` §12.6, `PARITY.md` §4.4).

use std::collections::HashMap;
use std::fmt;
use std::path::Path;

use crate::cli::CliError;

/// Set the host used when no layer supplies one (`cli.py:237`).
pub const DEFAULT_HOST: &str = "192.168.1.1";
/// Set the user used when no layer supplies one (`cli.py:238`).
pub const DEFAULT_USER: &str = "admin";

/// List the environment keys for the host, highest priority first.
const HOST_KEYS: [&str; 2] = ["SAGEMCOM_HOST", "SALTROUTER_HOST"];
/// List the environment keys for the user, highest priority first.
const USER_KEYS: [&str; 2] = ["SAGEMCOM_USER", "SALTROUTER_USER"];
/// List the environment keys for the password, highest priority first.
const PASSWORD_KEYS: [&str; 4] = [
    "SAGEMCOM_PASSWORD",
    "SAGEMCOM_PW",
    "SALTROUTER_PASSWORD",
    "SALTROUTER_PW",
];

/// Hold the connection settings of one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Set the modem host, either a bare address or a full URL.
    pub host: String,
    /// Set the login user.
    pub user: String,
}

/// Hold the settings that one run resolved from every layer.
pub struct ResolvedConfig {
    /// Hold the host and user pair.
    pub config: Config,
    /// Hold the resolved password; the type never prints it.
    pub password: Option<String>,
}

impl fmt::Debug for ResolvedConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ResolvedConfig")
            .field("config", &self.config)
            .field("password", &self.password.as_ref().map(|_| "redacted"))
            .finish()
    }
}

/// Hold the values that came from the command line.
#[derive(Default, Clone, PartialEq, Eq)]
pub struct ConfigFlags {
    /// Set the `--host` value.
    pub host: Option<String>,
    /// Set the `--user` value.
    pub user: Option<String>,
    /// Set the `--password` value.
    pub password: Option<String>,
}

impl fmt::Debug for ConfigFlags {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ConfigFlags")
            .field("host", &self.host)
            .field("user", &self.user)
            .field("password", &HiddenPassword(self.password.as_deref()))
            .finish()
    }
}

/// Format an optional password without printing its value.
pub(crate) struct HiddenPassword<'a>(pub(crate) Option<&'a str>);

impl fmt::Debug for HiddenPassword<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(_) => formatter.write_str("\"***\""),
            None => formatter.write_str("None"),
        }
    }
}

/// Hold the non-flag sources of one run.
///
/// The environment is a function so a unit test supplies it without touching
/// the process environment.
#[derive(Clone, Copy)]
pub struct LayeredSources<'a> {
    env: &'a dyn Fn(&str) -> Option<String>,
    env_file: Option<&'a Path>,
    cli_toml: Option<&'a Path>,
}

impl fmt::Debug for LayeredSources<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LayeredSources")
            .field("env_file", &self.env_file)
            .field("cli_toml", &self.cli_toml)
            .finish_non_exhaustive()
    }
}

impl<'a> LayeredSources<'a> {
    /// Build the source set for one run.
    #[must_use]
    pub fn new(
        env: &'a dyn Fn(&str) -> Option<String>,
        env_file: Option<&'a Path>,
        cli_toml: Option<&'a Path>,
    ) -> Self {
        Self {
            env,
            env_file,
            cli_toml,
        }
    }

    /// Read the `.env` file and the `cli.toml` file.
    ///
    /// # Errors
    ///
    /// Return [`CliError::Usage`] when an explicit `cli.toml` path is
    /// unreadable or malformed. A missing file is an absent layer, and a
    /// malformed `.env` file is not an error (`config.py:14-15`).
    fn load(&self) -> Result<Layers<'_>, CliError> {
        let env_file = match self.env_file {
            Some(path) => read_env_file(path),
            None => HashMap::new(),
        };
        let (toml_host, toml_user) = match self.cli_toml {
            Some(path) => {
                let parsed = read_cli_toml(path)?;
                (parsed.modem.host, parsed.modem.user)
            }
            None => (None, None),
        };
        Ok(Layers {
            env: self.env,
            env_file,
            toml_host,
            toml_user,
        })
    }
}

/// Hold the loaded lower-priority layers.
struct Layers<'a> {
    env: &'a dyn Fn(&str) -> Option<String>,
    env_file: HashMap<String, String>,
    toml_host: Option<String>,
    toml_user: Option<String>,
}

impl Layers<'_> {
    /// Return the real environment value, else the `.env` value for the key.
    fn value(&self, key: &str) -> Option<String> {
        (self.env)(key).or_else(|| self.env_file.get(key).cloned())
    }

    /// Return the first key from `keys` that has a value.
    fn first(&self, keys: &[&str]) -> Option<String> {
        keys.iter().find_map(|key| self.value(key))
    }
}

/// Read the modem section of `cli.toml` (`DESIGN.md` §12.6).
#[derive(Debug, Default, serde::Deserialize)]
struct CliToml {
    /// Hold the `[modem]` table; the other tables belong to later layers.
    #[serde(default)]
    modem: ModemSection,
}

/// Hold the host and user keys of the `[modem]` table.
#[derive(Debug, Default, serde::Deserialize)]
struct ModemSection {
    host: Option<String>,
    user: Option<String>,
}

/// Resolve the host, user and password for one run.
///
/// # Errors
///
/// Return [`CliError::Usage`] when an explicit `cli.toml` path is unreadable
/// or malformed. A missing file is an absent layer.
pub fn resolve(
    flags: ConfigFlags,
    sources: LayeredSources<'_>,
) -> Result<ResolvedConfig, CliError> {
    let layers = sources.load()?;
    let ConfigFlags {
        host,
        user,
        password,
    } = flags;
    let host = host
        .or_else(|| layers.first(&HOST_KEYS))
        .or_else(|| layers.toml_host.clone())
        .unwrap_or_else(|| DEFAULT_HOST.to_owned());
    let user = user
        .or_else(|| layers.first(&USER_KEYS))
        .or_else(|| layers.toml_user.clone())
        .unwrap_or_else(|| DEFAULT_USER.to_owned());
    let password = password.or_else(|| layers.first(&PASSWORD_KEYS));
    Ok(ResolvedConfig {
        config: Config { host, user },
        password,
    })
}

/// Read one value from the process environment.
///
/// This is the only function in the CLI that reads the environment, as the
/// workspace `clippy.toml` asks.
#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "the config module is the single environment reader"
)]
pub fn process_env(key: &str) -> Option<String> {
    std::env::var_os(key).and_then(|value| value.into_string().ok())
}

/// Read an `.env` file without changing the process environment.
fn read_env_file(path: &Path) -> HashMap<String, String> {
    let Ok(entries) = dotenvy::from_path_iter(path) else {
        return HashMap::new();
    };
    entries.filter_map(std::result::Result::ok).collect()
}

/// Read and parse one `cli.toml` file.
///
/// A missing file is an absent layer, not an error.
fn read_cli_toml(path: &Path) -> Result<CliToml, CliError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(CliToml::default());
        }
        Err(error) => {
            return Err(CliError::Usage(format!(
                "cannot read config {}: {error}",
                path.display()
            )));
        }
    };
    toml::from_str(&text)
        .map_err(|error| CliError::Usage(format!("invalid config {}: {error}", path.display())))
}

#[cfg(test)]
mod tests;

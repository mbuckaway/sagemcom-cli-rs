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
use std::path::{Path, PathBuf};

use crate::cli::{CliError, Format};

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
    /// Hold the output format, or `None` for the built-in `json` default.
    pub output_format: Option<Format>,
    /// Hold the extra certificate authority PEM path, if any.
    pub ca_cert: Option<PathBuf>,
    /// Set whether TLS verification is disabled.
    pub insecure: bool,
}

impl fmt::Debug for ResolvedConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ResolvedConfig")
            .field("config", &self.config)
            .field("password", &self.password.as_ref().map(|_| "redacted"))
            .field("output_format", &self.output_format)
            .field("ca_cert", &self.ca_cert)
            .field("insecure", &self.insecure)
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
    /// Set the `--output` format.
    pub output: Option<Format>,
    /// Set the `--ca-cert` path.
    pub ca_cert: Option<PathBuf>,
    /// Set the `--insecure` flag.
    pub insecure: bool,
}

impl fmt::Debug for ConfigFlags {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ConfigFlags")
            .field("host", &self.host)
            .field("user", &self.user)
            .field("password", &HiddenPassword(self.password.as_deref()))
            .field("output", &self.output)
            .field("ca_cert", &self.ca_cert)
            .field("insecure", &self.insecure)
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

/// Hold the default `.env` paths and `cli.toml` path of one run.
#[derive(Debug, Default)]
struct DefaultPaths {
    env_files: Vec<PathBuf>,
    cli_toml: Option<PathBuf>,
}

/// Hold the non-flag sources of one run.
///
/// The environment is a function so a unit test supplies it without touching
/// the process environment.
#[derive(Clone)]
pub struct LayeredSources<'a> {
    env: &'a dyn Fn(&str) -> Option<String>,
    env_files: Vec<PathBuf>,
    cli_toml: Option<PathBuf>,
}

impl fmt::Debug for LayeredSources<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LayeredSources")
            .field("env_files", &self.env_files)
            .field("cli_toml", &self.cli_toml)
            .finish_non_exhaustive()
    }
}

impl<'a> LayeredSources<'a> {
    /// Build the source set for one run.
    #[must_use]
    pub fn new(
        env: &'a dyn Fn(&str) -> Option<String>,
        env_file: Option<&Path>,
        cli_toml: Option<&Path>,
    ) -> Self {
        Self::from_paths(
            env,
            env_file.map(Path::to_path_buf).into_iter().collect(),
            cli_toml.map(Path::to_path_buf),
        )
    }

    /// Build the source set from explicit paths.
    fn from_paths(
        env: &'a dyn Fn(&str) -> Option<String>,
        env_files: Vec<PathBuf>,
        cli_toml: Option<PathBuf>,
    ) -> Self {
        Self {
            env,
            env_files,
            cli_toml,
        }
    }

    /// Read every `.env` file and the `cli.toml` file.
    ///
    /// # Errors
    ///
    /// Return [`CliError::Usage`] when an explicit `cli.toml` path is
    /// unreadable or malformed. A missing file is an absent layer, and a
    /// malformed `.env` file is not an error (`config.py:14-15`).
    fn load(&self) -> Result<Layers<'_>, CliError> {
        let env_file = read_env_files(&self.env_files);
        let toml = match &self.cli_toml {
            Some(path) => read_cli_toml(path)?,
            None => CliToml::default(),
        };
        Ok(Layers {
            env: self.env,
            env_file,
            toml_host: toml.modem.host,
            toml_user: toml.modem.user,
            toml_output_format: toml.output.format,
            toml_ca_cert: toml.tls.ca_cert,
            toml_insecure: toml.tls.insecure,
        })
    }
}

impl LayeredSources<'static> {
    /// Build the source set for the binary from the process environment.
    ///
    /// The `.env` files load in order: the `--env-file` value, `./.env`,
    /// `~/.config/sagemcom/.env` and the legacy `~/.config/saltrouter/.env`.
    /// The `cli.toml` path is the `--config` value, else
    /// `$XDG_CONFIG_HOME/sagemcom/cli.toml`, else
    /// `~/.config/sagemcom/cli.toml`.
    #[must_use]
    pub fn from_process(env_file: Option<&Path>, cli_toml: Option<&Path>) -> Self {
        let paths = default_paths(&process_env, env_file, cli_toml);
        let env: &'static dyn Fn(&str) -> Option<String> = &process_env;
        Self::from_paths(env, paths.env_files, paths.cli_toml)
    }
}

/// Discover the default `.env` paths and `cli.toml` path from one lookup.
fn default_paths(
    env: &dyn Fn(&str) -> Option<String>,
    flag_env_file: Option<&Path>,
    flag_cli_toml: Option<&Path>,
) -> DefaultPaths {
    let home = env("HOME");
    let mut env_files = Vec::new();
    if let Some(path) = flag_env_file {
        env_files.push(path.to_path_buf());
    }
    env_files.push(PathBuf::from(".env"));
    if let Some(home) = home.as_deref() {
        env_files.push(PathBuf::from(home).join(".config/sagemcom/.env"));
        env_files.push(PathBuf::from(home).join(".config/saltrouter/.env"));
    }
    let xdg_cli = env("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(|dir| PathBuf::from(dir).join("sagemcom/cli.toml"));
    let home_cli = home
        .as_deref()
        .map(|home| PathBuf::from(home).join(".config/sagemcom/cli.toml"));
    DefaultPaths {
        env_files,
        cli_toml: flag_cli_toml
            .map(Path::to_path_buf)
            .or(xdg_cli)
            .or(home_cli),
    }
}

/// Hold the loaded lower-priority layers.
struct Layers<'a> {
    env: &'a dyn Fn(&str) -> Option<String>,
    env_file: HashMap<String, String>,
    toml_host: Option<String>,
    toml_user: Option<String>,
    toml_output_format: Option<Format>,
    toml_ca_cert: Option<PathBuf>,
    toml_insecure: bool,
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

/// Read the modem, output and TLS sections of `cli.toml` (`DESIGN.md` §12.6).
#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CliToml {
    /// Hold the `[modem]` table.
    #[serde(default)]
    modem: ModemSection,
    /// Hold the `[output]` table.
    #[serde(default)]
    output: OutputSection,
    /// Hold the `[tls]` table.
    #[serde(default)]
    tls: TlsSection,
}

/// Hold the host and user keys of the `[modem]` table.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ModemSection {
    host: Option<String>,
    user: Option<String>,
}

/// Hold the `[output]` table.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct OutputSection {
    format: Option<Format>,
}

/// Hold the `[tls]` table.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct TlsSection {
    ca_cert: Option<PathBuf>,
    insecure: bool,
}

/// Resolve the settings for one run.
///
/// # Errors
///
/// Return [`CliError::Usage`] when an explicit `cli.toml` path is unreadable
/// or malformed. A missing file is an absent layer.
pub fn resolve(
    flags: ConfigFlags,
    sources: &LayeredSources<'_>,
) -> Result<ResolvedConfig, CliError> {
    let layers = sources.load()?;
    let ConfigFlags {
        host,
        user,
        password,
        output,
        ca_cert,
        insecure,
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
        output_format: output.or(layers.toml_output_format),
        ca_cert: ca_cert.or(layers.toml_ca_cert),
        insecure: insecure || layers.toml_insecure,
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

/// Read the `.env` files without changing the process environment.
///
/// The first file that supplies a key wins, matching
/// `os.environ.setdefault` in `config.py:25`.
fn read_env_files(paths: &[PathBuf]) -> HashMap<String, String> {
    let mut values = HashMap::new();
    for path in paths {
        let Ok(entries) = dotenvy::from_path_iter(path) else {
            continue;
        };
        for (key, value) in entries.flatten() {
            values.entry(key).or_insert(value);
        }
    }
    values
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

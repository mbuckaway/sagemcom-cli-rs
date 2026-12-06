// SPDX-License-Identifier: MIT

//! Define the command-line interface root, its shared flags and `get`.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use sagemcom_api::{
    ApiError, Client, ClientConfig, RandNonceSource, ReqwestTransport, TransportError,
};
use serde_json::Value;

use crate::config::{self, ConfigFlags, LayeredSources, ResolvedConfig};

/// Parse the top-level `sagemcom` command line.
#[derive(Debug, Parser)]
#[command(name = "sagemcom", version, about)]
pub struct Cli {
    /// Hold the flags that every command shares.
    #[command(flatten)]
    pub global: GlobalArgs,
    /// Select the command to run.
    #[command(subcommand)]
    pub command: Command,
}

/// Select one command.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Read one node value.
    #[command(about = "Return the value at one XPath expression.")]
    Get {
        /// Set the path to read.
        #[arg(help = "Set the XPath expression to read.")]
        xpath: String,
    },
}

/// Hold the global flags that every command shares.
#[derive(Debug, Default, Args)]
pub struct GlobalArgs {
    /// Set the modem host or URL.
    #[arg(long, value_name = "ADDRESS", global = true)]
    pub host: Option<String>,

    /// Set the GUI user name.
    #[arg(long, value_name = "NAME", global = true)]
    pub user: Option<String>,

    /// Set the GUI password. Prefer an environment variable or a .env file.
    #[arg(long, short = 'p', value_name = "PASSWORD", global = true)]
    pub password: Option<String>,

    /// Read settings from this TOML file.
    #[arg(long, value_name = "PATH", global = true)]
    pub config: Option<PathBuf>,

    /// Read secrets from this .env file.
    #[arg(long, value_name = "PATH", global = true)]
    pub env_file: Option<PathBuf>,

    /// Trust the certificate authority in this PEM file.
    #[arg(long, value_name = "PATH", global = true)]
    pub ca_cert: Option<PathBuf>,

    /// Disable TLS certificate verification.
    #[arg(long, global = true)]
    pub insecure: bool,
}

impl GlobalArgs {
    /// Collect the credential flags for the configuration resolver.
    #[must_use]
    pub fn config_flags(&self) -> ConfigFlags {
        ConfigFlags {
            host: self.host.clone(),
            user: self.user.clone(),
            password: self.password.clone(),
        }
    }
}

/// Report a command-line failure.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CliError {
    /// Report that the caller used the command line incorrectly.
    #[error("{0}")]
    Usage(String),
    /// Report a failure returned by the modem API.
    #[error(transparent)]
    Api(#[from] ApiError),
}

impl CliError {
    /// Return the process exit code for this error.
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => USAGE_EXIT_CODE,
            Self::Api(_) => UNEXPECTED_EXIT_CODE,
        }
    }
}

/// Set the exit code for a usage error from the oracle (`cli.py:37`).
const USAGE_EXIT_CODE: u8 = 2;
/// Set the exit code for an unexpected failure (`cli.py:37`).
const UNEXPECTED_EXIT_CODE: u8 = 1;
/// Report a run without any password (`cli.py:121-123`).
const NO_PASSWORD: &str =
    "no password: set SAGEMCOM_PASSWORD (or SAGEMCOM_PW), a .env file, or --password";

/// Run the parsed command and return the value that it read.
///
/// # Errors
///
/// Return [`CliError`] when the settings cannot be resolved, the transport
/// cannot be built, no password is available, or the modem request fails.
pub async fn run(cli: Cli) -> Result<Value, CliError> {
    let Cli { global, command } = cli;
    let resolved = resolve_config(&global)?;
    match command {
        Command::Get { xpath } => get_value(&global, &resolved, &xpath).await,
    }
}

/// Resolve the settings from the global flags and the process environment.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the explicit `--config` file cannot be read
/// or parsed.
fn resolve_config(global: &GlobalArgs) -> Result<ResolvedConfig, CliError> {
    config::resolve(
        global.config_flags(),
        LayeredSources::new(
            &config::process_env,
            global.env_file.as_deref(),
            global.config.as_deref(),
        ),
    )
}

/// Log in and read one node value.
async fn get_value(
    global: &GlobalArgs,
    resolved: &ResolvedConfig,
    xpath: &str,
) -> Result<Value, CliError> {
    let Some(password) = resolved.password.clone() else {
        return Err(CliError::Api(ApiError::Authentication(
            NO_PASSWORD.to_owned(),
        )));
    };
    let transport = build_transport(global)?;
    let config = ClientConfig {
        host: resolved.config.host.clone(),
        user: resolved.config.user.clone(),
        password,
    };
    let mut client = Client::new(transport, config, RandNonceSource);
    client.login().await?;
    Ok(client.get_value_by_xpath(xpath).await?)
}

/// Build the HTTP transport from the global TLS flags.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the transport cannot be built, which
/// includes an unreadable `--ca-cert` path and an invalid PEM.
pub fn build_transport(args: &GlobalArgs) -> Result<ReqwestTransport, CliError> {
    let mut transport = ReqwestTransport::new().map_err(CliError::from)?;
    if let Some(path) = args.ca_cert.as_deref() {
        transport = transport.with_ca_cert(path).map_err(CliError::from)?;
    }
    if args.insecure {
        transport = transport.with_insecure(true);
    }
    Ok(transport)
}

impl From<TransportError> for CliError {
    fn from(error: TransportError) -> Self {
        Self::Usage(error.to_string())
    }
}

#[cfg(test)]
mod tests;

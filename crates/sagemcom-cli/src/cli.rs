// SPDX-License-Identifier: MIT

//! Define the command-line interface root, its shared flags and `get`.

use std::fmt;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use sagemcom_api::{
    ApiError, ApiMode, BoxFuture, Client, ClientConfig, EncryptionMethod, RandNonceSource,
    ReqwestTransport, TransportError,
};
use serde_json::Value;

use crate::config::{self, ConfigFlags, HiddenPassword, LayeredSources, ResolvedConfig};

/// Parse the top-level `sagemcom` command line.
#[derive(Parser)]
#[command(name = "sagemcom", version, about)]
pub struct Cli {
    /// Hold the flags that every command shares.
    #[command(flatten)]
    pub global: GlobalArgs,
    /// Select the command to run.
    #[command(subcommand)]
    pub command: Command,
}

impl fmt::Debug for Cli {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Cli")
            .field("global", &self.global)
            .field("command", &self.command)
            .finish()
    }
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
#[derive(Default, Args)]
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

impl fmt::Debug for GlobalArgs {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GlobalArgs")
            .field("host", &self.host)
            .field("user", &self.user)
            .field("password", &HiddenPassword(self.password.as_deref()))
            .field("config", &self.config)
            .field("env_file", &self.env_file)
            .field("ca_cert", &self.ca_cert)
            .field("insecure", &self.insecure)
            .finish()
    }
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
        crate::exit::exit_code(self)
    }
}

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
    run_with(&resolved, command, move |config, xpath| {
        login_and_read(global, config, xpath)
    })
    .await
}

/// Run one command with a caller-supplied fetch operation.
///
/// # Errors
///
/// Return [`CliError::Api`] with [`ApiError::Authentication`] when no password
/// is available, or the error that the fetch operation returns.
async fn run_with<F>(
    resolved: &ResolvedConfig,
    command: Command,
    fetch: F,
) -> Result<Value, CliError>
where
    F: FnOnce(ClientConfig, String) -> BoxFuture<'static, Result<Value, CliError>>,
{
    match command {
        Command::Get { xpath } => execute_get(resolved, xpath, fetch).await,
    }
}

/// Build one client configuration and hand it to the fetch operation.
///
/// # Errors
///
/// Return [`CliError::Api`] with [`ApiError::Authentication`] when no password
/// is available, or the error that the fetch operation returns.
async fn execute_get<F>(
    resolved: &ResolvedConfig,
    xpath: String,
    fetch: F,
) -> Result<Value, CliError>
where
    F: FnOnce(ClientConfig, String) -> BoxFuture<'static, Result<Value, CliError>>,
{
    let Some(password) = resolved.password.as_deref() else {
        return Err(CliError::Api(ApiError::Authentication(
            NO_PASSWORD.to_owned(),
        )));
    };
    let config = ClientConfig {
        host: resolved.config.host.clone(),
        user: resolved.config.user.clone(),
        password: password.to_owned(),
        saltrouter_compat: false,
        authentication_method: EncryptionMethod::Sha512,
        api_mode: ApiMode::Legacy,
    };
    fetch(config, xpath).await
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

/// Log in through the real transport and read one node value.
fn login_and_read(
    global: GlobalArgs,
    config: ClientConfig,
    xpath: String,
) -> BoxFuture<'static, Result<Value, CliError>> {
    Box::pin(async move {
        let transport = build_transport(&global)?;
        let mut client = Client::new(transport, config, RandNonceSource);
        client.login().await?;
        Ok(client.get_value_by_xpath(&xpath).await?)
    })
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

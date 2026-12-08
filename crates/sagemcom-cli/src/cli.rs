// SPDX-License-Identifier: MIT

//! Define the command-line interface root, its shared flags and `get`.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, Parser, Subcommand, ValueEnum};
use sagemcom_api::{
    ApiError, ApiMode, BoxFuture, Client, ClientConfig, EncryptionMethod, RandNonceSource,
    ReqwestTransport, TransportError,
};
use serde_json::Value;

use crate::config::{self, ConfigFlags, HiddenPassword, LayeredSources, ResolvedConfig};
use crate::output::{self, OutputOptions};

/// Set the timeout that applies when `--timeout` is absent.
const DEFAULT_TIMEOUT_SECS: f64 = 30.0;

/// Set the fallback for a hand-built [`GlobalArgs`] with an invalid timeout.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Select one output format.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// Write compact JSON.
    #[default]
    Json,
    /// Write two-space indented JSON.
    Pretty,
    /// Write one JSON value per line.
    Jsonl,
    /// Write tab-separated rows.
    Tsv,
    /// Write the value without JSON quoting.
    Raw,
}

/// Parse one positive, finite number of seconds.
fn parse_timeout(value: &str) -> Result<f64, String> {
    let seconds: f64 = value
        .parse()
        .map_err(|_| format!("`{value}` is not a number of seconds"))?;
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err(format!(
            "the timeout must be a positive finite number of seconds, got `{value}`"
        ));
    }
    Ok(seconds)
}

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
    /// Manage the host settings.
    Host {
        /// Select one host command.
        #[command(subcommand)]
        command: HostCommand,
    },
    /// Manage the Wi-Fi settings.
    Wifi {
        /// Select one Wi-Fi command.
        #[command(subcommand)]
        command: WifiCommand,
    },
    /// Manage the DHCP settings.
    Dhcp {
        /// Select one DHCP command.
        #[command(subcommand)]
        command: DhcpCommand,
    },
    /// Manage the port-forwarding rules.
    Portfw {
        /// Select one port-forwarding command.
        #[command(subcommand)]
        command: PortfwCommand,
    },
    /// Manage the DMZ settings.
    Dmz {
        /// Select one DMZ command.
        #[command(subcommand)]
        command: DmzCommand,
    },
    /// Manage the `UPnP` settings.
    Upnp {
        /// Select one `UPnP` command.
        #[command(subcommand)]
        command: UpnpCommand,
    },
    /// Manage the firewall settings.
    Firewall {
        /// Select one firewall command.
        #[command(subcommand)]
        command: FirewallCommand,
    },
    /// Manage the dynamic DNS settings.
    Ddns {
        /// Select one dynamic DNS command.
        #[command(subcommand)]
        command: DdnsCommand,
    },
    /// Run one diagnostic check.
    Diag {
        /// Select one diagnostic command.
        #[command(subcommand)]
        command: DiagCommand,
    },
    /// Manage the system settings.
    System {
        /// Select one system command.
        #[command(subcommand)]
        command: SystemCommand,
    },
}

/// Select one host command. No leaf is registered until its task lands.
#[derive(Debug, Subcommand)]
pub enum HostCommand {}

/// Select one Wi-Fi command. No leaf is registered until its task lands.
#[derive(Debug, Subcommand)]
pub enum WifiCommand {}

/// Select one DHCP command. No leaf is registered until its task lands.
#[derive(Debug, Subcommand)]
pub enum DhcpCommand {}

/// Select one port-forwarding command. No leaf is registered until its task lands.
#[derive(Debug, Subcommand)]
pub enum PortfwCommand {}

/// Select one DMZ command. No leaf is registered until its task lands.
#[derive(Debug, Subcommand)]
pub enum DmzCommand {}

/// Select one `UPnP` command. No leaf is registered until its task lands.
#[derive(Debug, Subcommand)]
pub enum UpnpCommand {}

/// Select one firewall command. No leaf is registered until its task lands.
#[derive(Debug, Subcommand)]
pub enum FirewallCommand {}

/// Select one dynamic DNS command. No leaf is registered until its task lands.
#[derive(Debug, Subcommand)]
pub enum DdnsCommand {}

/// Select one diagnostic command. No leaf is registered until its task lands.
#[derive(Debug, Subcommand)]
pub enum DiagCommand {}

/// Select one system command. No leaf is registered until its task lands.
#[derive(Debug, Subcommand)]
pub enum SystemCommand {}

/// Hold the global flags that every command shares.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the root flags mirror the oracle options and stay flat for `--help`"
)]
#[derive(Args)]
pub struct GlobalArgs {
    /// Set the modem host or URL.
    #[arg(long, value_name = "ADDRESS", global = true)]
    pub host: Option<String>,

    /// Set the GUI user name.
    #[arg(short = 'u', long, value_name = "NAME", global = true)]
    pub user: Option<String>,

    /// Set the GUI password. The value is visible in the process list. Prefer
    /// an environment variable or a .env file.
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

    /// Set the output format.
    #[arg(short = 'o', long, value_name = "FORMAT", global = true)]
    pub output: Option<Format>,

    /// Set the comma-separated fields to keep.
    #[arg(short = 'f', long, value_name = "FIELDS", global = true)]
    pub fields: Option<String>,

    /// Filter list rows with one `key` expression. Repeatable.
    #[arg(short = 'w', long = "where", value_name = "EXPR", global = true)]
    pub where_: Vec<String>,

    /// Set the maximum number of list rows.
    #[arg(short = 'n', long, value_name = "ROWS", global = true)]
    pub limit: Option<usize>,

    /// Do not redact passwords and keys.
    #[arg(long, global = true)]
    pub show_secrets: bool,

    /// Print the actions instead of sending them.
    #[arg(long, global = true)]
    pub dry_run: bool,

    /// Confirm a delete or a disruptive action.
    #[arg(short = 'y', long, global = true)]
    pub yes: bool,

    /// Set the HTTP timeout in seconds.
    #[arg(
        long,
        value_name = "SECONDS",
        default_value_t = DEFAULT_TIMEOUT_SECS,
        value_parser = parse_timeout,
        global = true
    )]
    pub timeout: f64,

    /// Do not reuse the cached modem session.
    #[arg(long, global = true)]
    pub no_cache: bool,
}

impl Default for GlobalArgs {
    fn default() -> Self {
        Self {
            host: None,
            user: None,
            password: None,
            config: None,
            env_file: None,
            ca_cert: None,
            insecure: false,
            output: None,
            fields: None,
            where_: Vec::new(),
            limit: None,
            show_secrets: false,
            dry_run: false,
            yes: false,
            timeout: DEFAULT_TIMEOUT_SECS,
            no_cache: false,
        }
    }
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
            .field("output", &self.output)
            .field("fields", &self.fields)
            .field("where_", &self.where_)
            .field("limit", &self.limit)
            .field("show_secrets", &self.show_secrets)
            .field("dry_run", &self.dry_run)
            .field("yes", &self.yes)
            .field("timeout", &self.timeout)
            .field("no_cache", &self.no_cache)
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
            output: self.output,
            ca_cert: self.ca_cert.clone(),
            insecure: self.insecure,
        }
    }

    /// Return the HTTP timeout as a duration.
    ///
    /// The value parser rejects a non-finite or non-positive value, so the
    /// fallback only covers a [`GlobalArgs`] built by code without the parser.
    #[must_use]
    pub fn duration(&self) -> Duration {
        match Duration::try_from_secs_f64(self.timeout) {
            Ok(duration) if !duration.is_zero() => duration,
            _ => DEFAULT_TIMEOUT,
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
    /// Report that a destructive action needs explicit confirmation.
    #[error("{message}")]
    Confirmation {
        /// Set the message that explains the missing confirmation.
        message: String,
        /// Hold the actions that the confirmed run would send.
        actions: Value,
    },
    /// Report that a named entity does not exist.
    #[error("no {what} matching '{ident}'")]
    NotFound {
        /// Set the kind of entity that the lookup requested.
        what: String,
        /// Set the identifier that the lookup searched for.
        ident: String,
    },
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

/// Hold the rendered result of one command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutput {
    /// Set the text for standard output; an empty text writes nothing.
    pub text: String,
    /// Hold the warnings to write to standard error first.
    pub warnings: Vec<String>,
}

/// Run the parsed command and return its rendered output.
///
/// # Errors
///
/// Return [`CliError`] when the settings cannot be resolved, a filter
/// expression is malformed, the transport cannot be built, no password is
/// available, or the modem request fails.
pub async fn run(cli: Cli) -> Result<RunOutput, CliError> {
    let Cli { global, command } = cli;
    let resolved = resolve_config(&global)?;
    let options = output_options(&global, &resolved)?;
    run_resolved(&resolved, command, &options, move |config, xpath| {
        login_and_read(global, config, xpath)
    })
    .await
}

/// Run one command through the output pipeline with a caller-supplied fetch.
///
/// # Errors
///
/// Return [`CliError::Api`] with [`ApiError::Authentication`] when no password
/// is available, the error that the fetch operation returns, or the pipeline
/// error.
#[expect(
    clippy::too_many_arguments,
    reason = "the four arguments are the seam's resolved config, command, output options and fetch"
)]
async fn run_resolved<F>(
    resolved: &ResolvedConfig,
    command: Command,
    options: &OutputOptions,
    fetch: F,
) -> Result<RunOutput, CliError>
where
    F: FnOnce(ClientConfig, String) -> BoxFuture<'static, Result<Value, CliError>>,
{
    let value = run_with(resolved, command, fetch).await?;
    Ok(RunOutput {
        text: output::emit(&value, options)?,
        warnings: Vec::new(),
    })
}

/// Build the output options from the global flags and the resolved config.
///
/// A flag wins over `cli.toml`, and `cli.toml` wins over the built-in `json`
/// default (`DESIGN.md` §12.6).
///
/// # Errors
///
/// Return [`CliError::Usage`] when a `--where` expression is malformed.
fn output_options(
    global: &GlobalArgs,
    resolved: &ResolvedConfig,
) -> Result<OutputOptions, CliError> {
    Ok(OutputOptions {
        format: global.output.or(resolved.output_format).unwrap_or_default(),
        fields: split_fields(global.fields.as_deref()),
        where_: output::parse_where(&global.where_)?,
        limit: global.limit,
        show_secrets: global.show_secrets,
    })
}

/// Split the comma-separated `--fields` value and trim each field.
fn split_fields(fields: Option<&str>) -> Vec<String> {
    fields.map_or_else(Vec::new, |text| {
        text.split(',').map(str::trim).map(str::to_owned).collect()
    })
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
        Command::Host { command } => match command {},
        Command::Wifi { command } => match command {},
        Command::Dhcp { command } => match command {},
        Command::Portfw { command } => match command {},
        Command::Dmz { command } => match command {},
        Command::Upnp { command } => match command {},
        Command::Firewall { command } => match command {},
        Command::Ddns { command } => match command {},
        Command::Diag { command } => match command {},
        Command::System { command } => match command {},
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
        &LayeredSources::from_process(global.env_file.as_deref(), global.config.as_deref()),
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

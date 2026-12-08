// SPDX-License-Identifier: MIT

//! Define the command-line interface root, its shared flags and `get`.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::{Args, Parser, Subcommand, ValueEnum};
use sagemcom_api::{
    Action, ApiError, ApiMode, Client, ClientConfig, EncryptionMethod, RandNonceSource,
    ReqwestTransport, SessionState, TransportError, decamelize_action_value,
};
use serde_json::{Value, json};

use crate::cache::{self, CacheIdentity, CachedSession, SessionCache};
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

/// Select how one `set` value is parsed (`cli.py:379-387`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum ValueKind {
    /// Parse a JSON literal, or keep the raw text.
    #[default]
    Auto,
    /// Keep the raw text.
    Str,
    /// Parse an integer.
    Int,
    /// Parse a boolean.
    Bool,
    /// Parse JSON.
    Json,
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
    if Duration::try_from_secs_f64(seconds).is_err() {
        return Err(format!(
            "the timeout is too large to represent, got `{value}`"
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
    /// Read one or more node values in one request.
    #[command(about = "Return the values at one or more XPath expressions.")]
    Get {
        /// Set the paths to read.
        #[arg(
            required = true,
            num_args = 1..,
            value_name = "XPATH",
            help = "Set one or more XPath expressions to read in one request."
        )]
        xpaths: Vec<String>,
    },
    /// Show the shape of a subtree.
    #[command(about = "Return the shape of a subtree, never its scalar values.")]
    Tree {
        /// Set the path to summarize.
        #[arg(
            value_name = "XPATH",
            default_value = "Device",
            help = "Set the XPath expression to summarize."
        )]
        xpath: String,
        /// Set the number of levels to expand.
        #[arg(
            short = 'd',
            long = "depth",
            value_name = "N",
            default_value_t = 1,
            help = "Set the number of levels to expand."
        )]
        depth: i64,
    },
    /// Describe one or more leaf nodes.
    #[command(about = "Return the value, type and restrictions of leaf XPaths.")]
    Describe {
        /// Set the paths to describe.
        #[arg(
            required = true,
            num_args = 1..,
            value_name = "XPATH",
            help = "Set one or more leaf XPath expressions to describe."
        )]
        xpaths: Vec<String>,
    },
    /// List every command with its arguments and options.
    #[command(about = "List every command with its arguments and options.")]
    Commands,
    /// Search the `XPath` catalog.
    #[command(about = "Search the XPath catalog extracted from the router web GUI.")]
    Paths {
        /// Set the terms that every catalog match must contain.
        #[arg(
            value_name = "TERMS",
            help = "Set the terms that every catalog match must contain."
        )]
        terms: Vec<String>,
    },
    /// Write one leaf value.
    #[command(about = "Write one leaf value with setValue.")]
    Set {
        /// Set the path to write.
        #[arg(value_name = "XPATH", help = "Set the leaf XPath expression to write.")]
        xpath: String,
        /// Set the value to write.
        #[arg(value_name = "VALUE", help = "Set the value to write.")]
        value: String,
        /// Select how the value is parsed.
        #[arg(
            short = 't',
            long = "type",
            value_name = "KIND",
            value_enum,
            default_value_t = ValueKind::Auto,
            help = "Parse VALUE as auto, str, int, bool or json."
        )]
        kind: ValueKind,
    },
    /// Add one child node.
    #[command(about = "Add one child node with addChild.")]
    Add {
        /// Set the parent path.
        #[arg(value_name = "XPATH", help = "Set the parent list XPath expression.")]
        xpath: String,
        /// Set the JSON value of the new child.
        #[arg(
            value_name = "VALUE_JSON",
            help = "Set the JSON value of the new child."
        )]
        value_json: String,
        /// Set an explicit uid for the new child.
        #[arg(
            long,
            value_name = "N",
            help = "Set an explicit uid for the new child."
        )]
        uid: Option<i64>,
    },
    /// Delete one child node.
    #[command(about = "Delete one child node with deleteChild.")]
    Delete {
        /// Set the path to delete.
        #[arg(value_name = "XPATH", help = "Set the XPath expression to delete.")]
        xpath: String,
    },
    /// Call one RPC method.
    #[command(about = "Call one RPC method on an XPath expression.")]
    Rpc {
        /// Set the target path.
        #[arg(value_name = "XPATH", help = "Set the XPath expression to call.")]
        xpath: String,
        /// Set the method name.
        #[arg(value_name = "METHOD", help = "Set the RPC method name.")]
        method: String,
        /// Set one parameter as key=value.
        #[arg(
            value_name = "KEY=VAL",
            help = "Set one parameter as key=value. Repeatable."
        )]
        params: Vec<String>,
        /// Set all parameters as a JSON object.
        #[arg(
            long = "json",
            value_name = "JSON",
            help = "Set all parameters as a JSON object."
        )]
        params_json: Option<String>,
    },
    /// Send a batch of actions from a file.
    #[command(about = "Send a JSON array of actions in one request.")]
    Batch {
        /// Set the file that holds the action array.
        #[arg(
            value_name = "FILE",
            help = "Set the file that holds a JSON array of actions."
        )]
        file: PathBuf,
    },
    /// Verify the credentials and open a session.
    #[command(about = "Verify the credentials and open a session.")]
    Login,
    /// Close the cached session.
    #[command(about = "Close the cached session.")]
    Logout,
    /// Show the one-shot health summary.
    #[command(about = "Return a one-shot health summary.")]
    Status,
    /// Show the device identity and system state.
    #[command(about = "Return the device identity and system state.")]
    Info {
        /// Include the process table.
        #[arg(long, help = "Include the process table.")]
        processes: bool,
    },
    /// List the connected devices.
    #[command(about = "List the connected devices.")]
    Hosts {
        /// Include inactive hosts.
        #[arg(short = 'a', long = "all", help = "Include inactive/remembered hosts.")]
        all: bool,
        /// Return the full host objects.
        #[arg(
            long,
            help = "Return the full host objects instead of the compact rows."
        )]
        raw: bool,
    },
    /// Show the internet interface.
    #[command(about = "Return the internet interface status.")]
    Wan {
        /// Return the full `IP_DATA` object.
        #[arg(long, help = "Return the full IP_DATA interface object.")]
        raw: bool,
    },
    /// Show the optical module.
    #[command(about = "Return the optical module status.")]
    Fiber,
    /// Show the LAN configuration.
    #[command(about = "Return the LAN configuration.")]
    Lan,
    /// Show the DNS settings.
    #[command(about = "Return the DNS settings.")]
    Dns,
    /// Show the clock and NTP state.
    #[command(about = "Return the clock and NTP state.")]
    Time,
    /// Show the telephony state.
    #[command(about = "Return the telephony state.")]
    Voice,
    /// Show the USB state.
    #[command(about = "Return the USB state.")]
    Usb,
    /// Show the LED power-saving state.
    #[command(about = "Return the LED power-saving state.")]
    Leds,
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

/// Select one host command.
#[derive(Debug, Subcommand)]
pub enum HostCommand {
    /// Show one host.
    #[command(about = "Return the full host object for one identifier.")]
    Show {
        /// Set the uid, MAC, IP or name of the host.
        #[arg(help = "Set the uid, MAC, IP or name of the host.")]
        ident: String,
    },
}

/// Select one Wi-Fi command.
#[derive(Debug, Subcommand)]
pub enum WifiCommand {
    /// List the Wi-Fi networks.
    #[command(about = "List the SSIDs joined with their access point and radio.")]
    List,
    /// Show one Wi-Fi network.
    #[command(about = "Return one network by alias, access-point alias or SSID.")]
    Show {
        /// Set the network identifier.
        #[arg(help = "Set the SSID alias, access-point alias or SSID name.")]
        ident: String,
    },
    /// List the radio settings.
    #[command(about = "Return the radio settings.")]
    Radios,
    /// List the wireless clients.
    #[command(about = "Return the wireless clients with their host names.")]
    Clients {
        /// Include inactive associations.
        #[arg(short = 'a', long = "all", help = "Include inactive associations.")]
        all: bool,
    },
    /// Show the last neighbor scan.
    #[command(about = "Return the last neighbor-scan payload.")]
    Neighbors,
}

/// Select one DHCP command.
#[derive(Debug, Subcommand)]
pub enum DhcpCommand {
    /// List the DHCP leases.
    #[command(about = "Return the current DHCP leases with host names.")]
    Leases {
        /// Include expired leases.
        #[arg(short = 'a', long = "all", help = "Include expired leases.")]
        all: bool,
    },
    /// List the static reservations.
    #[command(about = "Return the static IP reservations.")]
    Reservations,
}

/// Select one port-forwarding command.
#[derive(Debug, Subcommand)]
pub enum PortfwCommand {
    /// List the port-forwarding rules.
    #[command(about = "Return the port-forwarding rules.")]
    List {
        /// Include DMZ and `UPnP`-created mappings.
        #[arg(
            short = 'a',
            long = "all",
            help = "Include DMZ and UPnP-created mappings."
        )]
        all: bool,
    },
}

/// Select one DMZ command.
#[derive(Debug, Subcommand)]
pub enum DmzCommand {
    /// Show the DMZ state.
    #[command(about = "Return the current DMZ state.")]
    Show,
}

/// Select one `UPnP` command.
#[derive(Debug, Subcommand)]
pub enum UpnpCommand {
    /// Show the `UPnP` state and its mappings.
    #[command(about = "Return the UPnP state and its mappings.")]
    Show,
}

/// Select one firewall command.
#[derive(Debug, Subcommand)]
pub enum FirewallCommand {
    /// Show the firewall settings.
    #[command(about = "Return the firewall level, config and interface settings.")]
    Show,
}

/// Select one dynamic DNS command.
#[derive(Debug, Subcommand)]
pub enum DdnsCommand {
    /// Show the dynamic DNS clients and providers.
    #[command(about = "Return the dynamic DNS clients and providers.")]
    Show,
}

/// Select one diagnostic command.
#[derive(Debug, Subcommand)]
pub enum DiagCommand {
    /// Show the ARP table.
    #[command(about = "Return the ARP table.")]
    Arp,
    /// Show the last speed-test results.
    #[command(about = "Return the last speed-test status and history.")]
    SpeedtestResults,
}

/// Select one system command.
#[derive(Debug, Subcommand)]
pub enum SystemCommand {
    /// Download the system log.
    #[command(about = "Download the router system log.")]
    Logs {
        /// Write the log file here instead of standard output.
        #[arg(
            long,
            value_name = "PATH",
            help = "Write the log file here instead of stdout."
        )]
        save: Option<PathBuf>,
        /// Keep only the last N lines.
        #[arg(long, value_name = "N", help = "Only the last N lines.")]
        tail: Option<i64>,
    },
    /// List the account profiles.
    #[command(about = "Return the account profiles and their permissions.")]
    Accounts,
}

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

/// Report a run without any password (`cli.py:115-117`).
const NO_PASSWORD: &str =
    "no password: set SALTROUTER_PASSWORD (or SALTROUTER_PW), a .env file, or --password";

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
    let context = RunContext {
        global: &global,
        resolved: &resolved,
        options: &options,
    };
    execute(&context, command).await
}

/// Hold the settings that every command shares.
pub(crate) struct RunContext<'a> {
    /// Hold the global flags.
    pub(crate) global: &'a GlobalArgs,
    /// Hold the resolved settings.
    pub(crate) resolved: &'a ResolvedConfig,
    /// Hold the output options.
    pub(crate) options: &'a OutputOptions,
}

/// Run one command with the resolved settings.
///
/// # Errors
///
/// Return the error of the command handler.
#[expect(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "the flat dispatch table mirrors the registered command tree"
)]
async fn execute(context: &RunContext<'_>, command: Command) -> Result<RunOutput, CliError> {
    match command {
        Command::Get { xpaths } => run_get(context, &xpaths).await,
        Command::Tree { xpath, depth } => crate::commands::run_tree(context, &xpath, depth).await,
        Command::Describe { xpaths } => crate::commands::run_describe(context, &xpaths).await,
        Command::Commands => crate::commands::run_commands(context),
        Command::Paths { terms } => crate::commands::run_paths(context, &terms),
        Command::Set { xpath, value, kind } => {
            crate::commands::run_set(context, &xpath, &value, kind).await
        }
        Command::Add {
            xpath,
            value_json,
            uid,
        } => crate::commands::run_add(context, &xpath, &value_json, uid).await,
        Command::Delete { xpath } => crate::commands::run_delete(context, &xpath).await,
        Command::Rpc {
            xpath,
            method,
            params,
            params_json,
        } => {
            crate::commands::run_rpc(context, &xpath, &method, &params, params_json.as_deref())
                .await
        }
        Command::Batch { file } => crate::commands::run_batch(context, &file).await,
        Command::Login => run_login(context).await,
        Command::Logout => run_logout(context).await,
        Command::Status => crate::commands::run_status(context).await,
        Command::Info { processes } => crate::commands::run_info(context, processes).await,
        Command::Hosts { all, raw } => crate::commands::run_hosts(context, all, raw).await,
        Command::Wan { raw } => crate::commands::run_wan(context, raw).await,
        Command::Fiber => crate::commands::run_fiber(context).await,
        Command::Lan => crate::commands::run_lan(context).await,
        Command::Dns => crate::commands::run_dns(context).await,
        Command::Time => crate::commands::run_time(context).await,
        Command::Voice => crate::commands::run_voice(context).await,
        Command::Usb => crate::commands::run_usb(context).await,
        Command::Leds => crate::commands::run_leds(context).await,
        Command::Host { command } => run_host_command(context, command).await,
        Command::Wifi { command } => run_wifi_command(context, command).await,
        Command::Dhcp { command } => run_dhcp_command(context, command).await,
        Command::Portfw { command } => run_portfw_command(context, command).await,
        Command::Dmz { command } => run_dmz_command(context, command).await,
        Command::Upnp { command } => run_upnp_command(context, command).await,
        Command::Firewall { command } => run_firewall_command(context, command).await,
        Command::Ddns { command } => run_ddns_command(context, command).await,
        Command::Diag { command } => run_diag_command(context, command).await,
        Command::System { command } => run_system_command(context, command).await,
    }
}

/// Run one host leaf.
///
/// # Errors
///
/// Return the error of the host handler.
async fn run_host_command(
    context: &RunContext<'_>,
    command: HostCommand,
) -> Result<RunOutput, CliError> {
    match command {
        HostCommand::Show { ident } => crate::commands::run_host_show(context, &ident).await,
    }
}

/// Run one Wi-Fi leaf.
///
/// # Errors
///
/// Return the error of the Wi-Fi handler.
async fn run_wifi_command(
    context: &RunContext<'_>,
    command: WifiCommand,
) -> Result<RunOutput, CliError> {
    match command {
        WifiCommand::List => crate::commands::run_wifi_list(context).await,
        WifiCommand::Show { ident } => crate::commands::run_wifi_show(context, &ident).await,
        WifiCommand::Radios => crate::commands::run_wifi_radios(context).await,
        WifiCommand::Clients { all } => crate::commands::run_wifi_clients(context, all).await,
        WifiCommand::Neighbors => crate::commands::run_wifi_neighbors(context).await,
    }
}

/// Run one DHCP leaf.
///
/// # Errors
///
/// Return the error of the DHCP handler.
async fn run_dhcp_command(
    context: &RunContext<'_>,
    command: DhcpCommand,
) -> Result<RunOutput, CliError> {
    match command {
        DhcpCommand::Leases { all } => crate::commands::run_dhcp_leases(context, all).await,
        DhcpCommand::Reservations => crate::commands::run_dhcp_reservations(context).await,
    }
}

/// Run one port-forwarding leaf.
///
/// # Errors
///
/// Return the error of the port-forwarding handler.
async fn run_portfw_command(
    context: &RunContext<'_>,
    command: PortfwCommand,
) -> Result<RunOutput, CliError> {
    match command {
        PortfwCommand::List { all } => crate::commands::run_portfw_list(context, all).await,
    }
}

/// Run one DMZ leaf.
///
/// # Errors
///
/// Return the error of the DMZ handler.
async fn run_dmz_command(
    context: &RunContext<'_>,
    command: DmzCommand,
) -> Result<RunOutput, CliError> {
    match command {
        DmzCommand::Show => crate::commands::run_dmz_show(context).await,
    }
}

/// Run one `UPnP` leaf.
///
/// # Errors
///
/// Return the error of the `UPnP` handler.
async fn run_upnp_command(
    context: &RunContext<'_>,
    command: UpnpCommand,
) -> Result<RunOutput, CliError> {
    match command {
        UpnpCommand::Show => crate::commands::run_upnp_show(context).await,
    }
}

/// Run one firewall leaf.
///
/// # Errors
///
/// Return the error of the firewall handler.
async fn run_firewall_command(
    context: &RunContext<'_>,
    command: FirewallCommand,
) -> Result<RunOutput, CliError> {
    match command {
        FirewallCommand::Show => crate::commands::run_firewall_show(context).await,
    }
}

/// Run one dynamic DNS leaf.
///
/// # Errors
///
/// Return the error of the dynamic DNS handler.
async fn run_ddns_command(
    context: &RunContext<'_>,
    command: DdnsCommand,
) -> Result<RunOutput, CliError> {
    match command {
        DdnsCommand::Show => crate::commands::run_ddns_show(context).await,
    }
}

/// Run one diagnostic leaf.
///
/// # Errors
///
/// Return the error of the diagnostic handler.
async fn run_diag_command(
    context: &RunContext<'_>,
    command: DiagCommand,
) -> Result<RunOutput, CliError> {
    match command {
        DiagCommand::Arp => crate::commands::run_diag_arp(context).await,
        DiagCommand::SpeedtestResults => crate::commands::run_diag_speedtest_results(context).await,
    }
}

/// Run one system leaf.
///
/// # Errors
///
/// Return the error of the system handler.
async fn run_system_command(
    context: &RunContext<'_>,
    command: SystemCommand,
) -> Result<RunOutput, CliError> {
    match command {
        SystemCommand::Logs { save, tail } => {
            crate::commands::run_system_logs(context, save.as_deref(), tail).await
        }
        SystemCommand::Accounts => crate::commands::run_system_accounts(context).await,
    }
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

/// Hold one built client and the session cache that it uses.
#[derive(Debug)]
pub(crate) struct BuiltClient {
    /// Hold the client for one command.
    pub(crate) client: Client<ReqwestTransport>,
    /// Hold the session cache, or `None` when the cache is disabled.
    pub(crate) cache: Option<SessionCache>,
    /// Hold the warning that a disabled cache produced.
    pub(crate) warning: Option<String>,
}

/// Build the modem client from the resolved settings and the session cache.
///
/// # Errors
///
/// Return [`CliError::Api`] with [`ApiError::Authentication`] when no password
/// is available, or [`CliError::Usage`] when the transport cannot be built.
pub(crate) fn build_client(
    global: &GlobalArgs,
    resolved: &ResolvedConfig,
) -> Result<BuiltClient, CliError> {
    build_client_with_cache_dir(global, resolved, cache::default_cache_dir().as_deref())
}

/// Build the modem client with an explicit cache directory.
///
/// The directory is a parameter so a unit test supplies one without changing
/// the process environment. A `None` directory disables the cache silently.
///
/// # Errors
///
/// Return [`CliError::Api`] with [`ApiError::Authentication`] when no password
/// is available, or [`CliError::Usage`] when the transport cannot be built.
fn build_client_with_cache_dir(
    global: &GlobalArgs,
    resolved: &ResolvedConfig,
    cache_dir: Option<&Path>,
) -> Result<BuiltClient, CliError> {
    let Some(password) = resolved.password.as_deref() else {
        return Err(CliError::Api(ApiError::Authentication(
            NO_PASSWORD.to_owned(),
        )));
    };
    let transport = build_transport(
        resolved.ca_cert.as_deref(),
        resolved.insecure,
        global.duration(),
    )?;
    let mut client = Client::new(
        transport,
        client_config(resolved, password),
        RandNonceSource,
    );
    let (cache, warning) = if global.no_cache {
        (None, None)
    } else if let Some(dir) = cache_dir {
        let identity = CacheIdentity {
            base_url: client.base_url(),
            user: resolved.config.user.clone(),
            password: password.to_owned(),
        };
        match cache::open(dir, &identity) {
            Ok(cache) => (Some(cache), None),
            Err(warning) => (None, Some(warning)),
        }
    } else {
        (None, None)
    };
    if let Some(cached) = cache.as_ref().and_then(SessionCache::load) {
        client.restore_session(cached.state);
    }
    Ok(BuiltClient {
        client,
        cache,
        warning,
    })
}

/// Return the client configuration for one resolved run.
fn client_config(resolved: &ResolvedConfig, password: &str) -> ClientConfig {
    ClientConfig {
        host: resolved.config.host.clone(),
        user: resolved.config.user.clone(),
        password: password.to_owned(),
        saltrouter_compat: false,
        authentication_method: EncryptionMethod::Sha512,
        api_mode: ApiMode::Legacy,
    }
}

/// Log in, save the session and render the login result.
///
/// # Errors
///
/// Return the client-build or login error, or the pipeline error.
async fn run_login(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let BuiltClient {
        mut client,
        cache,
        warning,
    } = build_client(context.global, context.resolved)?;
    client.login().await?;
    let state = client.session_state();
    let mut warnings: Vec<String> = warning.into_iter().collect();
    warnings.extend(save_session(cache.as_ref(), state.clone()));
    let value = json!({
        "ok": true,
        "host": client.base_url(),
        "user": context.resolved.config.user.clone(),
        "session_id": state.session_id,
    });
    finish(&value, warnings, context.options)
}

/// Log out, clear the cache and render the logout result.
///
/// Clear the cache first, so a failed logout never leaves a stale session file
/// behind. The oracle swallows a transport or API failure from the `logOut`
/// request (`client.py:237-243`); a local cache warning stays on stderr and
/// never fails the command.
///
/// # Errors
///
/// Return the client-build error or the output pipeline error.
async fn run_logout(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let BuiltClient {
        mut client,
        cache,
        warning,
    } = build_client(context.global, context.resolved)?;
    let mut warnings: Vec<String> = warning.into_iter().collect();
    warnings.extend(clear_cache(cache.as_ref()));
    if client.is_logged_in() {
        // Best effort: the oracle ignores a failed `logOut` (`client.py:237-243`).
        client.logout().await.unwrap_or_default();
    }
    finish(&json!({"ok": true}), warnings, context.options)
}

/// Read one or more node values, reusing the cached session when it is valid.
///
/// One xpath prints its value. Several xpaths share one request and print
/// `{xpath: value}`, where a failed action becomes `{xpath: {"error": …}}`
/// (`cli.py:319-333`).
///
/// A session error clears the cache so the next run logs in again.
///
/// # Errors
///
/// Return the client-build error, the read error, or the pipeline error.
async fn run_get(context: &RunContext<'_>, xpaths: &[String]) -> Result<RunOutput, CliError> {
    let BuiltClient {
        mut client,
        cache,
        warning,
    } = build_client(context.global, context.resolved)?;
    match read_values(&mut client, xpaths).await {
        Ok(value) => {
            let mut warnings: Vec<String> = warning.into_iter().collect();
            warnings.extend(save_session(cache.as_ref(), client.session_state()));
            finish(&value, warnings, context.options)
        }
        Err(error) => {
            if clears_cache(&error) {
                // The read error is the one the caller reports; a failed
                // cleanup must not mask it.
                let _ = clear_cache(cache.as_ref());
            }
            Err(CliError::Api(error))
        }
    }
}

/// Read the requested values and build the result value.
async fn read_values(
    client: &mut Client<ReqwestTransport>,
    xpaths: &[String],
) -> Result<Value, ApiError> {
    if let [xpath] = xpaths {
        return read_raw_value(client, xpath).await;
    }
    if !client.is_logged_in() {
        client.login().await?;
    }
    let actions = xpaths
        .iter()
        .map(|xpath| Action::get_value(xpath))
        .collect();
    let outcomes = client.execute_actions(actions).await?;
    Ok(crate::commands::multi_value(xpaths, outcomes))
}

/// Read one xpath through the raw action primitive.
///
/// The raw primitive keeps every callback, so a predicate that matches several
/// nodes yields the list that the oracle returns (`cli.py:325`). The value is
/// then unwrapped and decamelized like `get_value_by_xpath`, so a single read
/// keeps the same shape as before.
async fn read_raw_value(
    client: &mut Client<ReqwestTransport>,
    xpath: &str,
) -> Result<Value, ApiError> {
    if !client.is_logged_in() {
        client.login().await?;
    }
    let outcomes = client
        .execute_actions(vec![Action::get_value(xpath)])
        .await?;
    let mut outcomes = outcomes;
    let outcome = match outcomes.len() {
        1 => outcomes.pop(),
        _ => None,
    };
    let Some(outcome) = outcome else {
        return Err(ApiError::Protocol(
            "expected one getValue outcome".to_owned(),
        ));
    };
    if !outcome.ok {
        return Err(crate::commands::action_error(&outcome));
    }
    let mut value = outcome
        .value
        .map_or(Value::Null, crate::commands::unwrap_single);
    decamelize_action_value(&mut value);
    Ok(value)
}

/// Save the session to the cache and return a warning when the write fails.
pub(crate) fn save_session(cache: Option<&SessionCache>, state: SessionState) -> Option<String> {
    let cache = cache?;
    let session = CachedSession {
        state,
        created: now_secs(),
    };
    cache
        .save(&session)
        .err()
        .map(|error| format!("session cache write failed: {error}"))
}

/// Remove the cached session and return a warning when the removal fails.
pub(crate) fn clear_cache(cache: Option<&SessionCache>) -> Option<String> {
    let cache = cache?;
    cache
        .clear()
        .err()
        .map(|error| format!("session cache clear failed: {error}"))
}

/// Return whether an error means the cached session is unusable.
pub(crate) fn clears_cache(error: &ApiError) -> bool {
    matches!(
        error,
        ApiError::Authentication(_) | ApiError::InvalidSession(_)
    )
}

/// Render one command result with the collected warnings.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the output pipeline cannot render.
pub(crate) fn finish(
    value: &Value,
    warnings: Vec<String>,
    options: &OutputOptions,
) -> Result<RunOutput, CliError> {
    Ok(RunOutput {
        text: output::emit(value, options)?,
        warnings,
    })
}

/// Return the current time in seconds since the Unix epoch.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |duration| duration.as_secs_f64())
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

/// Build the HTTP transport from the resolved TLS settings and the timeout.
///
/// Apply the certificate authority, the insecure flag and the resolved timeout
/// on every build.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the transport cannot be built, which
/// includes an unreadable `--ca-cert` path and an invalid PEM.
pub fn build_transport(
    ca_cert: Option<&Path>,
    insecure: bool,
    timeout: Duration,
) -> Result<ReqwestTransport, CliError> {
    let mut transport = ReqwestTransport::new().map_err(CliError::from)?;
    if let Some(path) = ca_cert {
        transport = transport.with_ca_cert(path).map_err(CliError::from)?;
    }
    if insecure {
        transport = transport.with_insecure(true);
    }
    Ok(transport.with_timeout(timeout))
}

impl From<TransportError> for CliError {
    fn from(error: TransportError) -> Self {
        Self::Usage(error.to_string())
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: MIT

//! Define the command-line interface root, its shared flags and `get`.

use std::fmt;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::{ArgAction, Args, Parser, Subcommand, ValueEnum};
use sagemcom_api::{
    Action, ApiError, ApiMode, Client, ClientConfig, EncryptionMethod, RandNonceSource,
    ReqwestTransport, SessionState, TransportError, decamelize_action_value,
};
use serde_json::{Value, json};

use crate::cache::{self, CacheIdentity, CachedSession, SessionCache};
use crate::config::{self, ConfigFlags, ResolvedConfig};
use crate::output::human::{HumanRender, HumanView, Palette};
use crate::output::{self, OutputOptions};

/// Select one output format.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// Write human-readable output.
    #[default]
    Human,
    /// Write compact JSON.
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

/// Select the color mode of the standard streams.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum ColorChoice {
    /// Color only when the stream is a terminal.
    #[default]
    Auto,
    /// Color even when the stream is not a terminal.
    Always,
    /// Never color.
    Never,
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

/// Select the write mode of `leds on|off` (`cli.py:1476-1493`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LedsMode {
    /// Turn the LEDs on, which disables power saving.
    On,
    /// Turn the LEDs off, which enables power saving.
    Off,
}

/// Hold one secret command-line value so `Debug` never prints it.
///
/// The global `--password` propagates to a subcommand by argument id. A leaf
/// that owns its own `--password` needs a blocker with the global id, so the
/// global value never reaches the leaf option; the blocker and the leaf value
/// use this type to stay out of `Debug` output.
#[derive(Clone)]
pub struct HiddenValue(String);

impl HiddenValue {
    /// Return the value.
    #[must_use]
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }

    /// Consume the value and return the text.
    #[must_use]
    pub(crate) fn into_string(self) -> String {
        self.0
    }
}

impl std::str::FromStr for HiddenValue {
    type Err = std::convert::Infallible;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(Self(value.to_owned()))
    }
}

impl From<&str> for HiddenValue {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl fmt::Debug for HiddenValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<redacted>")
    }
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
    /// Show the LED power-saving state, or set it.
    #[command(about = "Return the LED power-saving state, or set it.")]
    Leds {
        /// Set the LEDs on or off; `off` enables power saving.
        #[arg(
            value_name = "MODE",
            value_enum,
            help = "Set the LEDs on or off (off dims them and enables power saving)."
        )]
        mode: Option<LedsMode>,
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
    /// Inspect and control the local daemon.
    #[command(about = "Inspect and control the local daemon over its Unix socket.")]
    Daemon {
        /// Select one daemon command.
        #[command(subcommand)]
        command: DaemonCommand,
    },
    /// Create, inspect and change the one configuration file.
    #[command(about = "Create, inspect and change the one configuration file.")]
    Config {
        /// Select one configuration command.
        #[command(subcommand)]
        command: ConfigCommand,
    },
}

/// Select one daemon command.
#[derive(Debug, Subcommand)]
pub enum DaemonCommand {
    /// Return the daemon status snapshot.
    #[command(about = "Return the daemon status snapshot.")]
    Status,
    /// Read or change the daemon configuration.
    #[command(about = "Read or change the daemon configuration.")]
    Config {
        /// Select one daemon configuration command.
        #[command(subcommand)]
        command: DaemonConfigCommand,
    },
    /// Run one health check cycle now.
    #[command(about = "Run one health check cycle now and return its result.")]
    CheckNow,
    /// Reboot the router through the daemon.
    #[command(about = "Reboot the router through the daemon (needs --yes).")]
    Reboot,
    /// Stop the daemon.
    #[command(about = "Stop the daemon and wait for its socket to disappear.")]
    Stop,
    /// Ask the daemon to re-read the configuration file.
    #[command(about = "Ask the daemon to re-read the configuration file.")]
    Reload,
}

/// Select one configuration command.
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Write the complete configuration template.
    #[command(about = "Write the complete configuration template.")]
    Init {
        /// Overwrite an existing configuration file.
        #[arg(long, help = "Overwrite an existing configuration file.")]
        force: bool,
    },
    /// Print the resolved configuration path.
    #[command(about = "Print the resolved configuration path.")]
    Path,
    /// Print every configuration key and its value.
    #[command(about = "Print every configuration key and its value.")]
    List,
    /// Print one configuration value.
    #[command(about = "Print one configuration value by its dotted key.")]
    Get {
        /// Set the dotted `section.field` key.
        #[arg(value_name = "KEY", help = "Set the dotted section.field key.")]
        key: String,
    },
    /// Change one configuration value and save the file.
    #[command(about = "Change one configuration value and save the file.")]
    Set {
        /// Set the dotted `section.field` key.
        #[arg(value_name = "KEY", help = "Set the dotted section.field key.")]
        key: String,
        /// Set the value. Omit it when `--stdin` supplies the value.
        #[arg(value_name = "VALUE", help = "Set the value; use --stdin to read it.")]
        value: Option<String>,
        /// Read the value from standard input.
        #[arg(
            long,
            conflicts_with = "value",
            help = "Read the value from standard input and trim one trailing newline."
        )]
        stdin: bool,
    },
    /// Migrate the old `cli.toml` and `daemon.toml`.
    #[command(about = "Migrate the old cli.toml and daemon.toml onto config.toml.")]
    Migrate {
        /// Set the directory that holds the old files.
        #[arg(
            long,
            value_name = "DIR",
            help = "Set the directory that holds cli.toml and daemon.toml; default is the config directory."
        )]
        from: Option<PathBuf>,
        /// Overwrite an existing configuration file.
        #[arg(long, help = "Overwrite an existing configuration file.")]
        force: bool,
        /// Read the password from this environment file.
        #[arg(
            long = "import-env-file",
            value_name = "PATH",
            help = "Read SAGEMCOM_PASSWORD or a related name from PATH for modem.password."
        )]
        import_env_file: Option<PathBuf>,
    },
    /// Run the configuration checklist.
    #[command(about = "Check the configuration file, its modes and the daemon socket.")]
    Doctor,
}

/// Select one daemon configuration command.
#[derive(Debug, Subcommand)]
pub enum DaemonConfigCommand {
    /// Return the redacted effective daemon configuration.
    #[command(about = "Return the redacted effective daemon configuration.")]
    Show,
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
    /// Rename one host.
    #[command(about = "Set the friendly name of one host.")]
    Rename {
        /// Set the uid, MAC, IP or name of the host.
        #[arg(help = "Set the uid, MAC, IP or name of the host.")]
        ident: String,
        /// Set the new friendly name.
        #[arg(help = "Set the new friendly name.")]
        name: String,
    },
    /// Set the device type of one host.
    #[command(about = "Set the device type of one host.")]
    SetType {
        /// Set the uid, MAC, IP or name of the host.
        #[arg(help = "Set the uid, MAC, IP or name of the host.")]
        ident: String,
        /// Set the device type, such as COMPUTER or TV.
        #[arg(
            value_name = "TYPE",
            help = "Set the device type, such as COMPUTER or TV."
        )]
        device_type: String,
    },
    /// Forget one host.
    #[command(about = "Remove one host from the device list.")]
    Forget {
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
    /// Change one Wi-Fi network.
    #[command(about = "Change one network's SSID, password, security or state.")]
    Set {
        /// Set the network identifier.
        #[arg(help = "Set the SSID alias, access-point alias or SSID name.")]
        ident: String,
        /// Set the new network name.
        #[arg(long, value_name = "SSID", help = "Set the new network name.")]
        ssid: Option<String>,
        /// Set the new WPA passphrase.
        #[arg(
            id = "wifi_password",
            long = "password",
            value_name = "PASSPHRASE",
            help = "Set the new WPA passphrase."
        )]
        password: Option<HiddenValue>,
        /// Hold the blocker for the root `--password` global.
        #[arg(
            id = "password",
            long = "gui-password",
            value_name = "PASSWORD",
            hide = true,
            help = "Set the GUI password. Prefer an environment variable."
        )]
        gui_password: Option<HiddenValue>,
        /// Set the security mode.
        #[arg(
            long,
            value_name = "MODE",
            help = "Set the security mode, such as WPA2_PERSONAL or NONE."
        )]
        security: Option<String>,
        /// Turn the network on.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "disable",
            help = "Turn the network on."
        )]
        enable: bool,
        /// Turn the network off.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "enable",
            help = "Turn the network off."
        )]
        disable: bool,
        /// Hide the SSID.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "visible",
            help = "Hide the SSID."
        )]
        hidden: bool,
        /// Broadcast the SSID.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "hidden",
            help = "Broadcast the SSID."
        )]
        visible: bool,
        /// Enable client isolation.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "no_isolation",
            help = "Enable client isolation."
        )]
        isolation: bool,
        /// Disable client isolation.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "isolation",
            help = "Disable client isolation."
        )]
        no_isolation: bool,
        /// Allow WPS.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "no_wps",
            help = "Allow WPS."
        )]
        wps: bool,
        /// Disallow WPS.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "wps",
            help = "Disallow WPS."
        )]
        no_wps: bool,
    },
    /// List the radio settings.
    #[command(about = "Return the radio settings.")]
    Radios,
    /// Change one radio.
    #[command(about = "Change a radio's channel, bandwidth, power or state.")]
    RadioSet {
        /// Set the radio alias, such as RADIO2G4 or RADIO5G.
        #[arg(value_name = "RADIO", help = "Set the radio alias, such as RADIO2G4.")]
        radio: String,
        /// Set the channel number or `auto`.
        #[arg(long, value_name = "CHANNEL", help = "Set the channel number or auto.")]
        channel: Option<String>,
        /// Set the channel bandwidth.
        #[arg(
            long,
            value_name = "BANDWIDTH",
            help = "Set the channel bandwidth, such as 20MHZ or AUTO."
        )]
        bandwidth: Option<String>,
        /// Turn the whole radio on.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "disable",
            help = "Turn the whole radio on."
        )]
        enable: bool,
        /// Turn the whole radio off.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "enable",
            help = "Turn the whole radio off."
        )]
        disable: bool,
        /// Set the transmit power percent.
        #[arg(
            long,
            value_name = "PERCENT",
            allow_hyphen_values = true,
            help = "Set the transmit power percent (-1 = auto)."
        )]
        power: Option<i64>,
    },
    /// Start WPS pairing on one network.
    #[command(about = "Start WPS push-button pairing on one network.")]
    Wps {
        /// Set the network identifier.
        #[arg(help = "Set the SSID alias, access-point alias or SSID name.")]
        ident: String,
    },
    /// Trigger a neighbor scan on one radio.
    #[command(about = "Trigger a neighbor AP scan on one radio.")]
    Scan {
        /// Set the radio alias.
        #[arg(
            value_name = "RADIO",
            default_value = "RADIO2G4",
            help = "Set the radio alias, such as RADIO2G4."
        )]
        radio: String,
    },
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
    /// Reserve one address for one MAC.
    #[command(about = "Reserve one address for one MAC or known host.")]
    Reserve {
        /// Set the MAC, or a host name or IP known to the router.
        #[arg(value_name = "MAC", help = "Set the MAC, or a known host name or IP.")]
        mac: String,
        /// Set the reserved IPv4 address.
        #[arg(value_name = "IP", help = "Set the reserved IPv4 address.")]
        ip: String,
    },
    /// Delete one reservation.
    #[command(about = "Delete one reservation by alias, MAC or IP.")]
    Unreserve {
        /// Set the reservation alias, MAC or IP.
        #[arg(help = "Set the reservation alias, MAC or IP.")]
        ident: String,
    },
    /// Change the DHCP server and pool settings.
    #[command(about = "Change the DHCP server and pool settings.")]
    Set {
        /// Turn the DHCP server on.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "disable",
            help = "Turn the DHCP server on."
        )]
        enable: bool,
        /// Turn the DHCP server off.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "enable",
            help = "Turn the DHCP server off."
        )]
        disable: bool,
        /// Set the first address of the pool.
        #[arg(long, value_name = "ADDRESS", help = "Set the first pool address.")]
        start: Option<String>,
        /// Set the last address of the pool.
        #[arg(long, value_name = "ADDRESS", help = "Set the last pool address.")]
        end: Option<String>,
        /// Set the lease time in seconds.
        #[arg(
            long = "lease-time",
            value_name = "SECONDS",
            allow_hyphen_values = true,
            help = "Set the lease time in seconds."
        )]
        lease_time: Option<i64>,
        /// Set the DNS servers handed out.
        #[arg(long, value_name = "SERVERS", help = "Set the DNS servers handed out.")]
        dns: Option<String>,
        /// Set the domain name handed out.
        #[arg(long, value_name = "DOMAIN", help = "Set the domain name handed out.")]
        domain: Option<String>,
    },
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
    /// Create one port-forwarding rule.
    #[command(about = "Create one port-forwarding rule.")]
    Add {
        /// Set the LAN target: an IP, or a host known to the router.
        #[arg(
            long,
            value_name = "ADDRESS",
            help = "Set the LAN target IP or known host."
        )]
        ip: String,
        /// Set the external port or range.
        #[arg(
            long = "ext-port",
            value_name = "PORT",
            help = "Set the external port or range, such as 443 or 5000-5010."
        )]
        ext_port: String,
        /// Set the internal start port.
        #[arg(
            long = "int-port",
            value_name = "PORT",
            allow_hyphen_values = true,
            help = "Set the internal start port; defaults to the external start."
        )]
        int_port: Option<i64>,
        /// Set the protocol.
        #[arg(
            long,
            value_name = "PROTO",
            default_value = "BOTH",
            value_parser = parse_proto,
            help = "Set the protocol: TCP, UDP or BOTH."
        )]
        proto: String,
        /// Set the description.
        #[arg(
            long,
            value_name = "TEXT",
            default_value = "",
            help = "Set the description."
        )]
        desc: String,
        /// Allow only one source address.
        #[arg(
            long = "remote-host",
            value_name = "ADDRESS",
            default_value = "",
            help = "Allow only this source IP address."
        )]
        remote_host: String,
        /// Create the rule disabled.
        #[arg(long, action = ArgAction::SetTrue, help = "Create the rule disabled.")]
        disabled: bool,
    },
    /// Delete rules by uid.
    #[command(about = "Delete rules by uid.")]
    Rm {
        /// Set the rule uids.
        #[arg(
            value_name = "UID",
            required = true,
            num_args = 1..,
            help = "Set the rule uids."
        )]
        uids: Vec<i64>,
    },
    /// Enable rules by uid.
    #[command(about = "Enable rules by uid.")]
    Enable {
        /// Set the rule uids.
        #[arg(
            value_name = "UID",
            required = true,
            num_args = 1..,
            help = "Set the rule uids."
        )]
        uids: Vec<i64>,
    },
    /// Disable rules by uid.
    #[command(about = "Disable rules by uid.")]
    Disable {
        /// Set the rule uids.
        #[arg(
            value_name = "UID",
            required = true,
            num_args = 1..,
            help = "Set the rule uids."
        )]
        uids: Vec<i64>,
    },
}

/// Select one DMZ command.
#[derive(Debug, Subcommand)]
pub enum DmzCommand {
    /// Show the DMZ state.
    #[command(about = "Return the current DMZ state.")]
    Show,
    /// Expose one target and enable DMZ.
    #[command(about = "Expose one target and enable DMZ.")]
    Set {
        /// Set the target IP, or a host known to the router.
        #[arg(value_name = "TARGET", help = "Set the target IP or known host.")]
        target: String,
    },
    /// Disable DMZ.
    #[command(about = "Disable DMZ.")]
    Off,
}

/// Select one `UPnP` command.
#[derive(Debug, Subcommand)]
pub enum UpnpCommand {
    /// Show the `UPnP` state and its mappings.
    #[command(about = "Return the UPnP state and its mappings.")]
    Show,
    /// Enable `UPnP`.
    #[command(about = "Enable UPnP IGD.")]
    On,
    /// Disable `UPnP`.
    #[command(about = "Disable UPnP IGD.")]
    Off,
}

/// Select one firewall command.
#[derive(Debug, Subcommand)]
pub enum FirewallCommand {
    /// Show the firewall settings.
    #[command(about = "Return the firewall level, config and interface settings.")]
    Show,
    /// Set the firewall level.
    #[command(about = "Set the firewall level.")]
    Level {
        /// Set the firewall level.
        #[arg(
            value_name = "LEVEL",
            value_parser = parse_firewall_level,
            help = "Set the firewall level: off, low, medium, high, advanced, custom or blocked."
        )]
        level: String,
    },
    /// Answer or drop ICMP echo on one interface.
    #[command(about = "Answer or drop ICMP echo on one interface.")]
    Ping {
        /// Set the ping state.
        #[arg(
            value_name = "STATE",
            value_parser = ["on", "off"],
            help = "Set the ping state: on or off."
        )]
        state: String,
        /// Set the interface alias.
        #[arg(
            long,
            value_name = "IFACE",
            default_value = "IP_DATA",
            help = "Set the interface alias."
        )]
        iface: String,
        /// Use IPv6 instead of IPv4.
        #[arg(long, help = "Use RespondToPing6 instead of RespondToPing4.")]
        v6: bool,
    },
}

/// Select one dynamic DNS command.
#[derive(Debug, Subcommand)]
pub enum DdnsCommand {
    /// Show the dynamic DNS clients and providers.
    #[command(about = "Return the dynamic DNS clients and providers.")]
    Show,
    /// Configure the first dynamic DNS client.
    #[command(about = "Configure the first dynamic DNS client.")]
    Set {
        /// Turn the client on.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "disable",
            help = "Turn the client on."
        )]
        enable: bool,
        /// Turn the client off.
        #[arg(
            long,
            action = ArgAction::SetTrue,
            conflicts_with = "enable",
            help = "Turn the client off."
        )]
        disable: bool,
        /// Set the provider name.
        #[arg(long, value_name = "SERVICE", help = "Set the provider name.")]
        service: Option<String>,
        /// Set the user name.
        #[arg(long, value_name = "NAME", help = "Set the user name.")]
        username: Option<String>,
        /// Set the password.
        #[arg(
            id = "ddns_password",
            long = "password",
            value_name = "PASSWORD",
            help = "Set the password."
        )]
        password: Option<HiddenValue>,
        /// Hold the blocker for the root `--password` global.
        #[arg(
            id = "password",
            long = "gui-password",
            value_name = "PASSWORD",
            hide = true,
            help = "Set the GUI password. Prefer an environment variable."
        )]
        gui_password: Option<HiddenValue>,
        /// Set the host name.
        #[arg(long, value_name = "NAME", help = "Set the host name.")]
        hostname: Option<String>,
    },
}

/// Select one diagnostic command.
#[derive(Debug, Subcommand)]
pub enum DiagCommand {
    /// Show the ARP table.
    #[command(about = "Return the ARP table.")]
    Arp,
    /// Ping one host from the router.
    #[command(about = "Ping one host from the router.")]
    Ping {
        /// Set the host to ping.
        #[arg(
            id = "target_host",
            value_name = "HOST",
            help = "Set the host to ping."
        )]
        host: String,
        /// Set the probe count.
        #[arg(
            short = 'c',
            long,
            value_name = "N",
            default_value_t = 4,
            allow_hyphen_values = true,
            help = "Set the probe count."
        )]
        count: i64,
        /// Set the source interface alias.
        #[arg(
            long,
            value_name = "IFACE",
            default_value = "IP_DATA",
            help = "Set the source interface alias."
        )]
        iface: String,
    },
    /// Trace the route to one host from the router.
    #[command(about = "Trace the route to one host from the router.")]
    Traceroute {
        /// Set the target host.
        #[arg(id = "target_host", value_name = "HOST", help = "Set the target host.")]
        host: String,
        /// Set the probes per hop.
        #[arg(
            short = 'c',
            long,
            value_name = "N",
            default_value_t = 3,
            allow_hyphen_values = true,
            help = "Set the probes per hop."
        )]
        count: i64,
        /// Set the source interface alias.
        #[arg(
            long,
            value_name = "IFACE",
            default_value = "IP_DATA",
            help = "Set the source interface alias."
        )]
        iface: String,
    },
    /// Resolve one host with the router resolver.
    #[command(about = "Resolve one host with the router resolver.")]
    Nslookup {
        /// Set the host to resolve.
        #[arg(
            id = "target_host",
            value_name = "HOST",
            help = "Set the host to resolve."
        )]
        host: String,
    },
    /// ARP-scan the LAN from the router.
    #[command(about = "ARP-scan the LAN from the router.")]
    Arping,
    /// Detect other DHCP servers on the LAN.
    #[command(about = "Detect other DHCP servers on the LAN.")]
    DhcpServers,
    /// Start a router-side speed test.
    #[command(about = "Start a router-side speed test.")]
    Speedtest {
        /// List the speed-test servers instead of running a test.
        #[arg(long, help = "List the speed-test servers instead of running a test.")]
        servers: bool,
    },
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
    /// Reboot the router (needs `--yes`); operator-only live.
    #[command(about = "Reboot the router (needs --yes). Operator-only live.")]
    Reboot,
    /// Factory reset the router (needs `--yes`); operator-only live.
    #[command(about = "Factory reset the router with reinitialize (needs --yes).")]
    FactoryReset {
        /// Set the optional `RestoreMode` passed to `reinitialize`.
        #[arg(
            long,
            value_name = "MODE",
            help = "Set the optional RestoreMode passed to reinitialize."
        )]
        mode: Option<String>,
    },
    /// Change the GUI password (needs `--yes`).
    #[command(about = "Change the GUI password (needs --yes).")]
    Password {
        /// Set the current password; defaults to the resolved one.
        #[arg(
            long,
            value_name = "PASSWORD",
            help = "Set the current password; defaults to the configured one."
        )]
        old: Option<HiddenValue>,
        /// Set the new password.
        #[arg(
            long,
            value_name = "PASSWORD",
            required = true,
            help = "Set the new password."
        )]
        new: HiddenValue,
    },
}

/// Resolve one Click flag pair to a three-state boolean.
///
/// The oracle's `--enable/--disable` pair defaults to `None`, so a leaf sends
/// only the parameters that the caller supplied (`cli.py:734-737`).
pub(crate) fn flag_pair(on: bool, off: bool) -> Option<bool> {
    match (on, off) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

/// Parse one firewall level the way the oracle canonicalises it
/// (`cli.py:1315`).
///
/// `advanced` keeps its mixed-case spelling; every other level is upper case.
fn parse_firewall_level(raw: &str) -> Result<String, String> {
    match raw.to_lowercase().as_str() {
        "off" => Ok("OFF".to_owned()),
        "low" => Ok("LOW".to_owned()),
        "medium" => Ok("MEDIUM".to_owned()),
        "high" => Ok("HIGH".to_owned()),
        "advanced" => Ok("Advanced".to_owned()),
        "custom" => Ok("CUSTOM".to_owned()),
        "blocked" => Ok("BLOCKED".to_owned()),
        _ => Err(format!("invalid firewall level: {raw}")),
    }
}

/// Parse one port-forwarding protocol (`cli.py:1170-1172`).
fn parse_proto(raw: &str) -> Result<String, String> {
    match raw.to_uppercase().as_str() {
        "TCP" => Ok("TCP".to_owned()),
        "UDP" => Ok("UDP".to_owned()),
        "BOTH" => Ok("BOTH".to_owned()),
        _ => Err(format!("invalid protocol: {raw}")),
    }
}

/// Hold the global flags that every command shares.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the root flags mirror the oracle options and stay flat for `--help`"
)]
#[derive(Args, Default)]
pub struct GlobalArgs {
    /// Set the modem host or URL.
    #[arg(long, value_name = "ADDRESS", global = true)]
    pub host: Option<String>,

    /// Set the GUI user name.
    #[arg(short = 'u', long, value_name = "NAME", global = true)]
    pub user: Option<String>,

    /// Set the GUI password. The value is visible in the process list. Prefer
    /// `sagemcom config set modem.password --stdin`.
    #[arg(
        id = "password",
        long = "password",
        short = 'p',
        value_name = "PASSWORD",
        global = true
    )]
    pub password: Option<HiddenValue>,

    /// Read settings from this TOML file.
    #[arg(long, value_name = "PATH", global = true)]
    pub config: Option<PathBuf>,

    /// Set the output format.
    #[arg(short = 'o', long, value_name = "FORMAT", global = true)]
    pub output: Option<Format>,

    /// Set the color mode of standard output and standard error.
    #[arg(long, value_name = "MODE", global = true)]
    pub color: Option<ColorChoice>,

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

    /// Do not reuse the cached modem session.
    #[arg(long, global = true)]
    pub no_cache: bool,
}

impl fmt::Debug for GlobalArgs {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GlobalArgs")
            .field("host", &self.host)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_value| "***"))
            .field("config", &self.config)
            .field("output", &self.output)
            .field("color", &self.color)
            .field("fields", &self.fields)
            .field("where_", &self.where_)
            .field("limit", &self.limit)
            .field("show_secrets", &self.show_secrets)
            .field("dry_run", &self.dry_run)
            .field("yes", &self.yes)
            .field("no_cache", &self.no_cache)
            .finish()
    }
}

impl GlobalArgs {
    /// Collect the flags for the configuration resolver.
    #[must_use]
    pub fn config_flags(&self) -> ConfigFlags {
        ConfigFlags {
            config: self.config.clone(),
            host: self.host.clone(),
            user: self.user.clone(),
            password: self
                .password
                .as_ref()
                .map(|value| value.expose().to_owned()),
            output: self.output,
        }
    }
}

/// Report a command-line failure.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CliError {
    /// Report that the caller used the command line incorrectly.
    #[error("{0}")]
    Usage(String),
    /// Report that the configuration cannot be loaded or validated.
    #[error("{0}")]
    Config(String),
    /// Report a failure returned by the modem API.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// Report that a destructive action needs explicit confirmation.
    #[error("{message}")]
    Confirmation {
        /// Set the message that explains the missing confirmation.
        message: String,
        /// Hold the actions that the confirmed run would send.
        ///
        /// The oracle's batch confirmation carries none, so the envelope omits
        /// the key without a null sentinel.
        actions: Option<Value>,
    },
    /// Report that a named entity does not exist.
    #[error("no {what} matching '{ident}'")]
    NotFound {
        /// Set the kind of entity that the lookup requested.
        what: String,
        /// Set the identifier that the lookup searched for.
        ident: String,
    },
    /// Report a daemon control-plane failure.
    #[error(transparent)]
    Daemon(#[from] crate::daemon_client::DaemonError),
}

impl CliError {
    /// Return the process exit code for this error.
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        crate::exit::exit_code(self)
    }
}

/// Report a run without any password.
const NO_PASSWORD: &str = "no password: run `sagemcom config set modem.password --stdin`, check \
                           `modem.password` in the config file, or pass --password";

/// Hold the rendered result of one command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutput {
    /// Set the text for standard output; an empty text writes nothing.
    pub text: String,
    /// Hold the warnings to write to standard error first.
    pub warnings: Vec<String>,
    /// Set the process exit code that this output reports.
    pub exit_code: u8,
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
    match command {
        // The configuration group must run before a configuration file exists.
        Command::Config { command } => crate::commands::config::run(&global, command).await,
        command => {
            let resolved = resolve_config(&global)?;
            let is_tty = std::io::stdout().is_terminal();
            let mut options = output_options(&global, &resolved, is_tty)?;
            options.human.view = HumanView::from_command(&command);
            let context = RunContext {
                global: &global,
                resolved: &resolved,
                options: &options,
            };
            execute(&context, command).await
        }
    }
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
        Command::Leds { mode } => match mode {
            Some(LedsMode::Off) => crate::commands::run_leds_set(context, true).await,
            Some(LedsMode::On) => crate::commands::run_leds_set(context, false).await,
            None => crate::commands::run_leds(context).await,
        },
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
        Command::Daemon { command } => match command {
            DaemonCommand::Status => crate::commands::run_daemon_status(context).await,
            DaemonCommand::Config { command } => match command {
                DaemonConfigCommand::Show => crate::commands::run_daemon_config_show(context).await,
            },
            DaemonCommand::CheckNow => crate::commands::run_daemon_check_now(context).await,
            DaemonCommand::Reboot => crate::commands::run_daemon_reboot(context).await,
            DaemonCommand::Stop => crate::commands::run_daemon_stop(context).await,
            DaemonCommand::Reload => crate::commands::run_daemon_reload(context).await,
        },
        // `run` routes this arm before it resolves a configuration, so a
        // configuration command still works when no file exists.
        Command::Config { command } => crate::commands::config::run(context.global, command).await,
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
        HostCommand::Rename { ident, name } => {
            crate::commands::run_host_rename(context, &ident, &name).await
        }
        HostCommand::SetType { ident, device_type } => {
            crate::commands::run_host_set_type(context, &ident, &device_type).await
        }
        HostCommand::Forget { ident } => crate::commands::run_host_forget(context, &ident).await,
    }
}

/// Run one Wi-Fi leaf.
///
/// # Errors
///
/// Return the error of the Wi-Fi handler.
#[expect(
    clippy::too_many_lines,
    reason = "the flat dispatch arms mirror the Wi-Fi leaves"
)]
async fn run_wifi_command(
    context: &RunContext<'_>,
    command: WifiCommand,
) -> Result<RunOutput, CliError> {
    match command {
        WifiCommand::List => crate::commands::run_wifi_list(context).await,
        WifiCommand::Show { ident } => crate::commands::run_wifi_show(context, &ident).await,
        WifiCommand::Set {
            ident,
            ssid,
            password,
            gui_password: _,
            security,
            enable,
            disable,
            hidden,
            visible,
            isolation,
            no_isolation,
            wps,
            no_wps,
        } => {
            crate::commands::run_wifi_set(
                context,
                &ident,
                &crate::commands::WifiSetOptions {
                    ssid,
                    password: password.map(HiddenValue::into_string),
                    security,
                    enable: flag_pair(enable, disable),
                    hidden: flag_pair(hidden, visible),
                    isolation: flag_pair(isolation, no_isolation),
                    wps: flag_pair(wps, no_wps),
                },
            )
            .await
        }
        WifiCommand::Radios => crate::commands::run_wifi_radios(context).await,
        WifiCommand::RadioSet {
            radio,
            channel,
            bandwidth,
            enable,
            disable,
            power,
        } => {
            crate::commands::run_wifi_radio_set(
                context,
                &radio,
                &crate::commands::WifiRadioSetOptions {
                    channel,
                    bandwidth,
                    enable: flag_pair(enable, disable),
                    power,
                },
            )
            .await
        }
        WifiCommand::Wps { ident } => crate::commands::run_wifi_wps(context, &ident).await,
        WifiCommand::Scan { radio } => crate::commands::run_wifi_scan(context, &radio).await,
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
        DhcpCommand::Reserve { mac, ip } => {
            crate::commands::run_dhcp_reserve(context, &mac, &ip).await
        }
        DhcpCommand::Unreserve { ident } => {
            crate::commands::run_dhcp_unreserve(context, &ident).await
        }
        DhcpCommand::Set {
            enable,
            disable,
            start,
            end,
            lease_time,
            dns,
            domain,
        } => {
            crate::commands::run_dhcp_set(
                context,
                &crate::commands::DhcpSetOptions {
                    enable: flag_pair(enable, disable),
                    start,
                    end,
                    lease_time,
                    dns,
                    domain,
                },
            )
            .await
        }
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
        PortfwCommand::Add {
            ip,
            ext_port,
            int_port,
            proto,
            desc,
            remote_host,
            disabled,
        } => {
            crate::commands::run_portfw_add(
                context,
                &crate::commands::PortfwAddOptions {
                    ip,
                    ext_port,
                    int_port,
                    proto,
                    desc,
                    remote_host,
                    disabled,
                },
            )
            .await
        }
        PortfwCommand::Rm { uids } => crate::commands::run_portfw_rm(context, &uids).await,
        PortfwCommand::Enable { uids } => crate::commands::run_portfw_enable(context, &uids).await,
        PortfwCommand::Disable { uids } => {
            crate::commands::run_portfw_disable(context, &uids).await
        }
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
        DmzCommand::Set { target } => crate::commands::run_dmz_set(context, &target).await,
        DmzCommand::Off => crate::commands::run_dmz_off(context).await,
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
        UpnpCommand::On => crate::commands::run_upnp_on(context).await,
        UpnpCommand::Off => crate::commands::run_upnp_off(context).await,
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
        FirewallCommand::Level { level } => {
            crate::commands::run_firewall_level(context, &level).await
        }
        FirewallCommand::Ping { state, iface, v6 } => {
            crate::commands::run_firewall_ping(
                context,
                &crate::commands::FirewallPingOptions {
                    state_on: state == "on",
                    iface,
                    v6,
                },
            )
            .await
        }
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
        DdnsCommand::Set {
            enable,
            disable,
            service,
            username,
            password,
            gui_password: _,
            hostname,
        } => {
            crate::commands::run_ddns_set(
                context,
                &crate::commands::DdnsSetOptions {
                    enable: flag_pair(enable, disable),
                    service,
                    username,
                    password: password.map(HiddenValue::into_string),
                    hostname,
                },
            )
            .await
        }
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
        DiagCommand::Ping { host, count, iface } => {
            crate::commands::run_diag_ping(
                context,
                &crate::commands::DiagProbe { host, count, iface },
            )
            .await
        }
        DiagCommand::Traceroute { host, count, iface } => {
            crate::commands::run_diag_traceroute(
                context,
                &crate::commands::DiagProbe { host, count, iface },
            )
            .await
        }
        DiagCommand::Nslookup { host } => crate::commands::run_diag_nslookup(context, &host).await,
        DiagCommand::Arping => crate::commands::run_diag_arping(context).await,
        DiagCommand::DhcpServers => crate::commands::run_diag_dhcp_servers(context).await,
        DiagCommand::Speedtest { servers } => {
            crate::commands::run_diag_speedtest(context, servers).await
        }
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
        SystemCommand::Reboot => crate::commands::run_system_reboot(context).await,
        SystemCommand::FactoryReset { mode } => {
            crate::commands::run_system_factory_reset(context, mode.as_deref()).await
        }
        SystemCommand::Password { old, new } => {
            crate::commands::run_system_password(
                context,
                old.as_ref().map(HiddenValue::expose),
                &new.into_string(),
            )
            .await
        }
    }
}

/// Build the output options from the global flags and the resolved config.
///
/// A `--output` flag wins over `output.format` for this run, and `--color`
/// wins over `output.color`.
///
/// # Errors
///
/// Return [`CliError::Usage`] when a `--where` expression is malformed.
fn output_options(
    global: &GlobalArgs,
    resolved: &ResolvedConfig,
    is_tty: bool,
) -> Result<OutputOptions, CliError> {
    let output_config = &resolved.config.output;
    let format = global
        .output
        .unwrap_or_else(|| format_from_config(output_config.format));
    let mode = effective_color_mode(global.color, output_config.color);
    let color = color_enabled(mode, is_tty);
    Ok(OutputOptions {
        format,
        fields: split_fields(global.fields.as_deref()),
        where_: output::parse_where(&global.where_)?,
        limit: global.limit,
        show_secrets: global.show_secrets,
        human: HumanRender {
            view: HumanView::Generic,
            color,
            palette: Palette::from_config(&output_config.colors),
        },
    })
}

/// Select the color mode from the flag when given, else the config value.
pub(crate) fn effective_color_mode(
    flag: Option<ColorChoice>,
    config: sagemcom_config::ColorMode,
) -> sagemcom_config::ColorMode {
    flag.map_or(config, color_mode_from_choice)
}

/// Return whether one color mode enables ANSI color for one stream.
pub(crate) fn color_enabled(mode: sagemcom_config::ColorMode, is_tty: bool) -> bool {
    match mode {
        sagemcom_config::ColorMode::Auto => is_tty,
        sagemcom_config::ColorMode::Always => true,
        sagemcom_config::ColorMode::Never => false,
    }
}

impl HumanView {
    /// Select the human layout for one command.
    ///
    /// Phase 5 adds the bespoke layouts for each command family.
    #[must_use]
    pub(crate) fn from_command(_command: &Command) -> Self {
        Self::Generic
    }
}

/// Map one configuration output format to the presentation format.
pub(crate) fn format_from_config(format: sagemcom_config::OutputFormat) -> Format {
    match format {
        sagemcom_config::OutputFormat::Human => Format::Human,
        sagemcom_config::OutputFormat::Json => Format::Json,
        sagemcom_config::OutputFormat::Pretty => Format::Pretty,
        sagemcom_config::OutputFormat::Jsonl => Format::Jsonl,
        sagemcom_config::OutputFormat::Tsv => Format::Tsv,
        sagemcom_config::OutputFormat::Raw => Format::Raw,
    }
}

/// Map one command-line color choice to the configuration color mode.
pub(crate) fn color_mode_from_choice(choice: ColorChoice) -> sagemcom_config::ColorMode {
    match choice {
        ColorChoice::Auto => sagemcom_config::ColorMode::Auto,
        ColorChoice::Always => sagemcom_config::ColorMode::Always,
        ColorChoice::Never => sagemcom_config::ColorMode::Never,
    }
}

/// Map one configuration protocol to the API mode.
pub(crate) fn api_mode(protocol: sagemcom_config::Protocol) -> ApiMode {
    match protocol {
        sagemcom_config::Protocol::Legacy => ApiMode::Legacy,
        sagemcom_config::Protocol::Rest => ApiMode::Rest,
        sagemcom_config::Protocol::Auto => ApiMode::Auto,
    }
}

/// Return the configured request timeout as a duration.
///
/// # Errors
///
/// Return [`CliError::Config`] when `connection.timeout_secs` cannot be
/// represented as a duration.
pub(crate) fn connection_timeout(
    config: &sagemcom_config::ConnectionConfig,
) -> Result<Duration, CliError> {
    Duration::try_from_secs_f64(config.timeout_secs).map_err(|_| {
        CliError::Config(format!(
            "invalid configuration: `connection.timeout_secs` cannot be represented as a \
             duration; run `sagemcom config set connection.timeout_secs <seconds>` (found {})",
            config.timeout_secs
        ))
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
/// is available, [`CliError::Usage`] when the transport cannot be built, or
/// [`CliError::Config`] when the timeout cannot be represented.
fn build_client_with_cache_dir(
    global: &GlobalArgs,
    resolved: &ResolvedConfig,
    cache_dir: Option<&Path>,
) -> Result<BuiltClient, CliError> {
    let password = resolved.config.modem.password.expose();
    if password.is_empty() {
        return Err(CliError::Api(ApiError::Authentication(
            NO_PASSWORD.to_owned(),
        )));
    }
    let connection = &resolved.config.connection;
    let ca_cert = (!connection.ca_cert.is_empty()).then_some(Path::new(&connection.ca_cert));
    let transport = build_transport(
        ca_cert,
        !connection.verify_tls,
        connection_timeout(connection)?,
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
            user: resolved.config.modem.user.clone(),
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
    let modem = &resolved.config.modem;
    let connection = &resolved.config.connection;
    ClientConfig {
        host: config::modem_address(&modem.host, modem.port),
        user: modem.user.clone(),
        password: password.to_owned(),
        saltrouter_compat: connection.saltrouter_compat,
        authentication_method: EncryptionMethod::Sha512,
        api_mode: api_mode(modem.protocol),
        min_request_interval: Duration::from_millis(connection.min_request_interval_ms),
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
    // A cached session is stale after a modem reboot; log in from a clean state.
    client.forget_session();
    client.login().await?;
    let state = client.session_state();
    let mut warnings: Vec<String> = warning.into_iter().collect();
    warnings.extend(save_session(cache.as_ref(), state.clone()));
    let value = json!({
        "ok": true,
        "host": client.base_url(),
        "user": context.resolved.config.modem.user.clone(),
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
        exit_code: 0,
    })
}

/// Return the current time in seconds since the Unix epoch.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |duration| duration.as_secs_f64())
}

/// Resolve the one configuration from the global flags.
///
/// # Errors
///
/// Return [`CliError::Config`] when the file cannot be loaded or validated, or
/// [`CliError::Usage`] when `--host` is malformed.
fn resolve_config(global: &GlobalArgs) -> Result<ResolvedConfig, CliError> {
    config::resolve(&global.config_flags(), &config::env_var)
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

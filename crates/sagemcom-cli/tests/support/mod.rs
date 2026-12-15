// SPDX-License-Identifier: MIT

//! Provide an in-process fake modem for loopback integration tests.
//!
//! The fake modem binds `127.0.0.1:0`, answers `POST /cgi/json-req`, records
//! every decoded request, and can be switched into one of five failure modes.
//! Fixture bodies are compiled in from `fixtures/python-sagemcom-api/`; the
//! `logOut` reply is the only synthesized body because the pin has no closed
//! `logOut` fixture.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Router, serve};
use sagemcom_api::auth::{auth_key_sha512, credential_sha512, sha512_hex};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// Set the legacy request path.
pub const REQUEST_PATH: &str = "/cgi/json-req";

/// Bind only the loopback interface on an ephemeral port.
const LOOPBACK: &str = "127.0.0.1:0";

/// Hold the committed `login_success` fixture.
const LOGIN_SUCCESS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/login_success.json"
));

/// Hold the committed `xpath_value` fixture.
const XPATH_VALUE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/xpath_value.json"
));

/// Hold a synthesized object `getValue` reply for the pretty-output test.
const XPATH_VALUE_OBJECT: &str = r#"{"reply":{"uid":0,"id":1,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[{"uid":1,"id":0,"error":{"code":16777238,"description":"XMO_NO_ERR"},"callbacks":[{"uid":1,"result":{"code":16777238,"description":"XMO_NO_ERR"},"xpath":"Device/DeviceInfo","parameters":{"value":{"serial":"A1B2","up":true}}}]}],"events":[]}}"#;

/// Hold a synthesized object `getValue` reply that carries a timestamp string.
const XPATH_VALUE_TIMESTAMP: &str = r#"{"reply":{"uid":0,"id":1,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[{"uid":1,"id":0,"error":{"code":16777238,"description":"XMO_NO_ERR"},"callbacks":[{"uid":1,"result":{"code":16777238,"description":"XMO_NO_ERR"},"xpath":"Device/DeviceInfo","parameters":{"value":{"serial":"A1B2","lastChange":"2026-12-07T16:04:58Z"}}}]}],"events":[]}}"#;

/// Hold the committed `login_auth_error` fixture.
const LOGIN_AUTH_ERROR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/login_auth_error.json"
));

/// Hold the committed `login_invalid_session` fixture.
const LOGIN_INVALID_SESSION: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/login_invalid_session.json"
));

/// Hold the synthesized `logOut` success reply.
///
/// The pin has no closed `logOut` fixture, so the harness answers the legacy
/// request-level success description that `Client::logout` accepts.
const LOGGED_OUT: &str = r#"{"reply":{"uid":0,"id":0,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[],"events":[]}}"#;

/// Hold the committed live `IP_DATA` read.
const WAN_IP_DATA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/wan_ip_data.json"
));

/// Hold the synthesized `status` reply with its five actions.
const CLI_STATUS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_status.json"
));

/// Hold the synthesized `info` reply.
const CLI_INFO: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_info.json"
));

/// Hold the synthesized `hosts` reply.
const CLI_HOSTS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_hosts.json"
));

/// Hold the synthesized `fiber` reply with its two actions.
const CLI_FIBER: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_fiber.json"
));

/// Hold the synthesized `fiber` reply whose optical action fails.
const CLI_FIBER_MISSING: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_fiber_missing.json"
));

/// Hold the synthesized `lan` reply with its three actions.
const CLI_LAN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_lan.json"
));

/// Hold the synthesized `dns` reply, with two forwarding entries.
const CLI_DNS: &str = r#"{"reply":{"uid":0,"id":1,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[{"uid":1,"id":0,"error":{"code":16777238,"description":"XMO_NO_ERR"},"callbacks":[{"uid":1,"result":{"code":16777238,"description":"XMO_NO_ERR"},"xpath":"Device/DNS","parameters":{"value":{"DNS":{"Client":{"HostName":"router","LocalDomains":"lan","Servers":[{"Alias":"Cloudflare","Enable":true,"Status":"Enabled","DNSServer":"1.1.1.1","Type":"Static"}]},"Relay":{"Enable":false,"Status":"Disabled","ForwardedQueries":0,"Forwardings":{"Forwarding":[{"uid":1,"DNSServer":"9.9.9.9","Enable":true},{"uid":2,"DNSServer":"","Enable":false}]}}}}}}]}],"events":[]}}"#;

/// Hold the synthesized `time` reply.
const CLI_TIME: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_time.json"
));

/// Hold the synthesized `voice` reply.
const CLI_VOICE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_voice.json"
));

/// Hold the synthesized `usb` reply.
const CLI_USB: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_usb.json"
));

/// Hold the synthesized `leds` read reply with its two actions.
const CLI_LEDS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_leds.json"
));

/// Hold the synthesized `host show` reply.
const CLI_HOST_SHOW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_host_show.json"
));

/// Hold the synthesized `wifi list` reply with its three actions.
const CLI_WIFI_LIST: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_wifi_list.json"
));

/// Hold the synthesized `wifi show` reply with its three actions.
const CLI_WIFI_SHOW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_wifi_show.json"
));

/// Hold the synthesized `wifi radios` reply.
const CLI_WIFI_RADIOS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_wifi_radios.json"
));

/// Hold the synthesized `wifi clients` reply with its three actions.
const CLI_WIFI_CLIENTS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_wifi_clients.json"
));

/// Hold the synthesized `wifi neighbors` reply.
const CLI_WIFI_NEIGHBORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_wifi_neighbors.json"
));

/// Hold a synthesized `SSIDs` reply whose network has no `Alias`.
const CLI_WIFI_SSIDS_NO_ALIAS: &str = r#"{"reply":{"uid":0,"id":1,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[{"uid":1,"id":0,"error":{"code":16777238,"description":"XMO_NO_ERR"},"callbacks":[{"uid":1,"result":{"code":16777238,"description":"XMO_NO_ERR"},"xpath":"Device/WiFi/SSIDs","parameters":{"value":[{"SSID":"home-5g","Enable":true,"LowerLayers":"Device/WiFi/Radios/Radio[RADIO5G]"}]}}]}],"events":[]}}"#;

/// Hold a synthesized `AccessPoints` reply whose access point has no `Alias`.
const CLI_WIFI_APS_NO_ALIAS: &str = r#"{"reply":{"uid":0,"id":1,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[{"uid":1,"id":0,"error":{"code":16777238,"description":"XMO_NO_ERR"},"callbacks":[{"uid":1,"result":{"code":16777238,"description":"XMO_NO_ERR"},"xpath":"Device/WiFi/AccessPoints","parameters":{"value":[{"SSIDReference":"Device/WiFi/SSIDs/SSID[Alias=\"WL_PRIV_5G\"]","Security":{"ModeEnabled":"WPA2_PERSONAL","KeyPassphrase":""}}]}}]}],"events":[]}}"#;

/// Hold a synthesized `StaticAddresses` reply whose row has no `Alias`.
const CLI_DHCP_RESERVATION_NO_ALIAS: &str = r#"{"reply":{"uid":0,"id":1,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[{"uid":1,"id":0,"error":{"code":16777238,"description":"XMO_NO_ERR"},"callbacks":[{"uid":1,"result":{"code":16777238,"description":"XMO_NO_ERR"},"xpath":"Device/DHCPv4/Server/Pools/Pool[Alias=\"DEFAULT_POOL\"]/StaticAddresses","parameters":{"value":[{"Chaddr":"AA:BB:CC:00:00:01","Yiaddr":"192.0.2.50","Enable":true}]}}]}],"events":[]}}"#;

/// Hold a synthesized `hosts` reply whose resolved host has no `PhysAddress`.
const CLI_HOSTS_NO_PHYS: &str = r#"{"reply":{"uid":0,"id":1,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[{"uid":1,"id":0,"error":{"code":16777238,"description":"XMO_NO_ERR"},"callbacks":[{"uid":1,"result":{"code":16777238,"description":"XMO_NO_ERR"},"xpath":"Device/Hosts/Hosts","parameters":{"value":[{"uid":5,"UserFriendlyName":"tablet","IPAddress":"192.0.2.60","Active":true,"AddressSource":"DHCP","LeaseTimeRemaining":3600}]}}]}],"events":[]}}"#;

/// Hold the synthesized `dhcp leases` reply with its two actions.
const CLI_DHCP_LEASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_dhcp_leases.json"
));

/// Hold the synthesized `dhcp reservations` reply.
const CLI_DHCP_RESERVATIONS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_dhcp_reservations.json"
));

/// Hold the synthesized `portfw list` reply.
const CLI_PORTFW_LIST: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_portfw_list.json"
));

/// Hold the synthesized `dmz show` reply.
const CLI_DMZ_SHOW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_dmz_show.json"
));

/// Hold the synthesized `firewall show` reply.
const CLI_FIREWALL_SHOW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_firewall_show.json"
));

/// Hold the synthesized `firewall ping` interface list.
const CLI_FIREWALL_INTERFACES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_firewall_interfaces.json"
));

/// Hold the synthesized `diag ping` interface uid.
const CLI_DIAG_IFACE_UID: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_diag_iface_uid.json"
));

/// Hold the synthesized `ddns show` reply.
const CLI_DDNS_SHOW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_ddns_show.json"
));

/// Hold the synthesized `upnp show` reply with its two actions.
const CLI_UPNP_SHOW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_upnp_show.json"
));

/// Hold the synthesized `diag arp` reply.
const CLI_DIAG_ARP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_diag_arp.json"
));

/// Hold the synthesized `diag speedtest-results` reply.
const CLI_DIAG_SPEEDTEST_RESULTS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_diag_speedtest_results.json"
));

/// Hold the synthesized `system logs` reply and the downloaded log text.
const CLI_SYSTEM_LOGS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_system_logs.json"
));

/// Hold the synthesized `system accounts` reply.
const CLI_SYSTEM_ACCOUNTS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_system_accounts.json"
));

/// Set the path of the vendor log download (`cli.py:1681`).
const LOG_PATH: &str = "/logs/vendor.log";

/// Hold the synthesized single-xpath `get` reply.
const CLI_GET_SINGLE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_get_single.json"
));

/// Hold the synthesized multi-xpath `get` reply.
const CLI_GET_MULTI: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_get_multi.json"
));

/// Hold the synthesized predicate `get` reply with two callbacks.
const CLI_GET_PREDICATE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_get_predicate.json"
));

/// Hold the synthesized multi-xpath `get` reply with one failed action.
const CLI_GET_MULTI_ERROR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_get_multi_error.json"
));

/// Hold the committed unknown-path error fixture.
const XPATH_UNKNOWN_PATH_ERROR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/xpath_unknown_path_error.json"
));

/// Hold the synthesized `tree` reply.
const CLI_TREE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_tree.json"
));

/// Hold the synthesized single-xpath `describe` reply.
const CLI_DESCRIBE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_describe.json"
));

/// Hold the synthesized multi-xpath `describe` reply with one failed read.
const CLI_DESCRIBE_MULTI: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/python-sagemcom-api/cli_describe_multi.json"
));

/// Hold a synthesized `Device/WiFi/BandSteering` reply.
const CLI_BAND_STEERING: &str = r#"{"reply":{"uid":0,"id":1,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[{"uid":1,"id":0,"error":{"code":16777238,"description":"XMO_NO_ERR"},"callbacks":[{"uid":1,"result":{"code":16777238,"description":"XMO_NO_ERR"},"xpath":"Device/WiFi/BandSteering","parameters":{"value":{"Enable":true,"Status":"DISABLED","BsdParameters":{"BsdScheme":2,"BSSTransition":true,"LegacyBandSteering":true,"BounceDetection":{"WindowTime":180,"Counts":2,"DwellTime":1800},"PhyRate":0,"AirtimeSlowestLink":0,"MessageLevelDebug":false}}}}]}],"events":[]}}"#;

/// Hold a synthesized `AccessPoint[Alias="PRIV1"]` MAC-filtering reply.
const CLI_WIFI_AP_MAC_FILTER: &str = r#"{"reply":{"uid":0,"id":1,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[{"uid":1,"id":0,"error":{"code":16777238,"description":"XMO_NO_ERR"},"callbacks":[{"uid":1,"result":{"code":16777238,"description":"XMO_NO_ERR"},"xpath":"Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]","parameters":{"value":{"Alias":"PRIV1","MACFiltering":{"Mode":"BLACKLIST","MACAddresses":["aa:bb:cc:00:00:01","aa:bb:cc:00:00:09"]}}}}]}],"events":[]}}"#;

/// Hold a synthesized advanced radio reply.
const CLI_RADIO_ADVANCED: &str = r#"{"reply":{"uid":0,"id":1,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[{"uid":1,"id":0,"error":{"code":16777238,"description":"XMO_NO_ERR"},"callbacks":[{"uid":1,"result":{"code":16777238,"description":"XMO_NO_ERR"},"xpath":"Device/WiFi/Radios/Radio[Alias=\"RADIO2G4\"]","parameters":{"value":{"Alias":"RADIO2G4","AutoChannelRefreshPeriod":900,"ExtensionChannel":"AUTO","GuardInterval":"AUTO","BeaconPeriod":100,"DTIMPeriod":1,"FragmentationThreshold":2346,"RTSThreshold":2347,"RetryLimit":7,"LongRetryLimit":6,"PreambleType":"AUTO","PacketAggregationEnable":true,"MCS":-1}}}]}],"events":[]}}"#;

/// Hold a synthesized `host show` reply whose host carries the control leaves.
const CLI_HOST_SHOW_CONTROLS: &str = r#"{"reply":{"uid":0,"id":1,"error":{"code":16777216,"description":"XMO_REQUEST_NO_ERR"},"actions":[{"uid":1,"id":0,"error":{"code":16777238,"description":"XMO_NO_ERR"},"callbacks":[{"uid":1,"result":{"code":16777238,"description":"XMO_NO_ERR"},"xpath":"Device/Hosts/Hosts","parameters":{"value":[{"uid":1,"UserFriendlyName":"laptop","IPAddress":"192.0.2.10","PhysAddress":"AA:BB:CC:00:00:01","Active":true,"InterfaceType":"Ethernet","AddressSource":"DHCP","UserDeviceType":"COMPUTER","LeaseTimeRemaining":3600,"UnblockHoursCount":4,"BlacklistStatus":true,"Hidden":true}]}}]}],"events":[]}}"#;

/// Name one harness reply body.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Fixture {
    /// Answer a `logIn` action with the committed `login_success` fixture.
    #[default]
    LoginSuccess,
    /// Answer a `logIn` action with the committed `login_auth_error` fixture.
    LoginAuthError,
    /// Answer a read with the committed `login_invalid_session` fixture.
    LoginInvalidSession,
    /// Answer a `logOut` action with the synthesized success reply.
    LoggedOut,
    /// Answer a `getValue` action with the committed `xpath_value` fixture.
    XpathValue,
    /// Answer a `getValue` action with a synthesized object value.
    XpathValueObject,
    /// Answer a `getValue` action with a synthesized object that holds a
    /// timestamp string.
    XpathValueTimestamp,
    /// Answer the `status` read with its synthesized five-action reply.
    CliStatus,
    /// Answer the `info` read with its synthesized reply.
    CliInfo,
    /// Answer the `hosts` read with its synthesized reply.
    CliHosts,
    /// Answer the `hosts` read with a host that has no `PhysAddress`.
    CliHostsNoPhys,
    /// Answer the `wan` read with the committed live `IP_DATA` fixture.
    WanIpData,
    /// Answer the `fiber` read with its synthesized two-action reply.
    CliFiber,
    /// Answer the `fiber` read with a failed optical action.
    CliFiberMissing,
    /// Answer the `lan` read with its synthesized three-action reply.
    CliLan,
    /// Answer the `dns` read with its synthesized reply.
    CliDns,
    /// Answer the `time` read with its synthesized reply.
    CliTime,
    /// Answer the `voice` read with its synthesized reply.
    CliVoice,
    /// Answer the `usb` read with its synthesized reply.
    CliUsb,
    /// Answer the `leds` read with its synthesized two-action reply.
    CliLeds,
    /// Answer the `host show` read with its synthesized reply.
    CliHostShow,
    /// Answer the `wifi list` read with its synthesized three-action reply.
    CliWifiList,
    /// Answer the `wifi show` read with its synthesized three-action reply.
    CliWifiShow,
    /// Answer the `wifi radios` read with its synthesized reply.
    CliWifiRadios,
    /// Answer the `wifi clients` read with its synthesized three-action reply.
    CliWifiClients,
    /// Answer the `wifi neighbors` read with its synthesized reply.
    CliWifiNeighbors,
    /// Answer the `SSIDs` read with a network that has no `Alias`.
    CliWifiSsidsNoAlias,
    /// Answer the `AccessPoints` read with an access point that has no `Alias`.
    CliWifiApsNoAlias,
    /// Answer the `dhcp leases` read with its synthesized two-action reply.
    CliDhcpLeases,
    /// Answer the `dhcp reservations` read with its synthesized reply.
    CliDhcpReservations,
    /// Answer the `StaticAddresses` read with a row that has no `Alias`.
    CliDhcpReservationNoAlias,
    /// Answer the `portfw list` read with its synthesized reply.
    CliPortfwList,
    /// Answer the `dmz show` read with its synthesized reply.
    CliDmzShow,
    /// Answer the `firewall show` read with its synthesized reply.
    CliFirewallShow,
    /// Answer the `firewall ping` interface read with its synthesized reply.
    CliFirewallInterfaces,
    /// Answer the `diag ping` interface uid read with its synthesized reply.
    CliDiagIfaceUid,
    /// Answer the `ddns show` read with its synthesized reply.
    CliDdnsShow,
    /// Answer the `upnp show` read with its synthesized two-action reply.
    CliUpnpShow,
    /// Answer the `diag arp` read with its synthesized reply.
    CliDiagArp,
    /// Answer the `diag speedtest-results` read with its synthesized reply.
    CliDiagSpeedtestResults,
    /// Answer the `system logs` URI action with its synthesized reply, and
    /// the log download with its `log_text`.
    CliSystemLogs,
    /// Answer the `system accounts` read with its synthesized reply.
    CliSystemAccounts,
    /// Answer a single-xpath `get` with its synthesized reply.
    CliGetSingle,
    /// Answer a multi-xpath `get` with its synthesized two-action reply.
    CliGetMulti,
    /// Answer a predicate `get` with its synthesized two-callback reply.
    CliGetPredicate,
    /// Answer a multi-xpath `get` with its synthesized failed second action.
    CliGetMultiError,
    /// Answer a `getValue` action with the committed unknown-path error.
    XpathUnknownPathError,
    /// Answer the `tree` read with its synthesized reply.
    CliTree,
    /// Answer a single-xpath `describe` with its synthesized capability.
    CliDescribe,
    /// Answer a multi-xpath `describe` with its synthesized failed second action.
    CliDescribeMulti,
    /// Answer the band-steering read with its synthesized reply.
    CliBandSteering,
    /// Answer the access-point MAC-filtering read with its synthesized reply.
    CliWifiApMacFilter,
    /// Answer the advanced radio read with its synthesized reply.
    CliRadioAdvanced,
    /// Answer the `host show` read with a host that carries the control leaves.
    CliHostShowControls,
}

impl Fixture {
    /// Return the reply body.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per fixture reply body keeps the registry exhaustive"
    )]
    pub fn body(self) -> &'static str {
        match self {
            Self::LoginSuccess => LOGIN_SUCCESS,
            Self::LoginAuthError => LOGIN_AUTH_ERROR,
            Self::LoginInvalidSession => LOGIN_INVALID_SESSION,
            Self::LoggedOut => LOGGED_OUT,
            Self::XpathValue => XPATH_VALUE,
            Self::XpathValueObject => XPATH_VALUE_OBJECT,
            Self::XpathValueTimestamp => XPATH_VALUE_TIMESTAMP,
            Self::CliStatus => CLI_STATUS,
            Self::CliInfo => CLI_INFO,
            Self::CliHosts => CLI_HOSTS,
            Self::CliHostsNoPhys => CLI_HOSTS_NO_PHYS,
            Self::WanIpData => WAN_IP_DATA,
            Self::CliFiber => CLI_FIBER,
            Self::CliFiberMissing => CLI_FIBER_MISSING,
            Self::CliLan => CLI_LAN,
            Self::CliDns => CLI_DNS,
            Self::CliTime => CLI_TIME,
            Self::CliVoice => CLI_VOICE,
            Self::CliUsb => CLI_USB,
            Self::CliLeds => CLI_LEDS,
            Self::CliHostShow => CLI_HOST_SHOW,
            Self::CliWifiList => CLI_WIFI_LIST,
            Self::CliWifiShow => CLI_WIFI_SHOW,
            Self::CliWifiRadios => CLI_WIFI_RADIOS,
            Self::CliWifiClients => CLI_WIFI_CLIENTS,
            Self::CliWifiNeighbors => CLI_WIFI_NEIGHBORS,
            Self::CliWifiSsidsNoAlias => CLI_WIFI_SSIDS_NO_ALIAS,
            Self::CliWifiApsNoAlias => CLI_WIFI_APS_NO_ALIAS,
            Self::CliDhcpLeases => CLI_DHCP_LEASES,
            Self::CliDhcpReservations => CLI_DHCP_RESERVATIONS,
            Self::CliDhcpReservationNoAlias => CLI_DHCP_RESERVATION_NO_ALIAS,
            Self::CliPortfwList => CLI_PORTFW_LIST,
            Self::CliDmzShow => CLI_DMZ_SHOW,
            Self::CliFirewallShow => CLI_FIREWALL_SHOW,
            Self::CliFirewallInterfaces => CLI_FIREWALL_INTERFACES,
            Self::CliDiagIfaceUid => CLI_DIAG_IFACE_UID,
            Self::CliDdnsShow => CLI_DDNS_SHOW,
            Self::CliUpnpShow => CLI_UPNP_SHOW,
            Self::CliDiagArp => CLI_DIAG_ARP,
            Self::CliDiagSpeedtestResults => CLI_DIAG_SPEEDTEST_RESULTS,
            Self::CliSystemLogs => CLI_SYSTEM_LOGS,
            Self::CliSystemAccounts => CLI_SYSTEM_ACCOUNTS,
            Self::CliGetSingle => CLI_GET_SINGLE,
            Self::CliGetMulti => CLI_GET_MULTI,
            Self::CliGetPredicate => CLI_GET_PREDICATE,
            Self::CliGetMultiError => CLI_GET_MULTI_ERROR,
            Self::XpathUnknownPathError => XPATH_UNKNOWN_PATH_ERROR,
            Self::CliTree => CLI_TREE,
            Self::CliDescribe => CLI_DESCRIBE,
            Self::CliDescribeMulti => CLI_DESCRIBE_MULTI,
            Self::CliBandSteering => CLI_BAND_STEERING,
            Self::CliWifiApMacFilter => CLI_WIFI_AP_MAC_FILTER,
            Self::CliRadioAdvanced => CLI_RADIO_ADVANCED,
            Self::CliHostShowControls => CLI_HOST_SHOW_CONTROLS,
        }
    }
}

/// Select one behaviour of the fake modem.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    /// Serve the dispatched fixture reply.
    #[default]
    Normal,
    /// Stop the listener so the next connection is refused.
    Refused,
    /// Hold the request without replying.
    Timeout,
    /// Reply with HTTP 500.
    Status500,
    /// Reply with the plain text `not json`.
    InvalidJson,
    /// Reply with a JSON body that holds a `0xff` byte.
    NonUtf8,
}

/// Hold one decoded request as typed data.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedRequest {
    /// Hold the first action method.
    pub method: String,
    /// Hold the percent-decoded xpath of the first action, if any.
    pub xpath: Option<String>,
    /// Hold every action method, in wire order.
    pub methods: Vec<String>,
    /// Hold every percent-decoded action xpath, in wire order.
    pub xpaths: Vec<String>,
    /// Hold the number of actions in the envelope.
    pub action_count: usize,
    /// Hold the decoded `req` envelope.
    pub request: Value,
}

/// Share the mode and the recording between the server and the test.
#[derive(Debug, Clone, Default)]
struct Shared {
    /// Set the current behaviour.
    mode: Arc<Mutex<Mode>>,
    /// Set the reply body for a `logIn` action.
    login_reply: Arc<Mutex<Fixture>>,
    /// Set the fallback reply body for a `getValue` action with an unmapped xpath.
    default_get_reply: Arc<Mutex<Option<Fixture>>>,
    /// Set one reply body per `getValue` xpath.
    get_replies: Arc<Mutex<BTreeMap<String, Fixture>>>,
    /// Set one reply body per `(method, xpath)` write override.
    write_replies: Arc<Mutex<BTreeMap<(String, String), Fixture>>>,
    /// Hold every decoded request in arrival order.
    recorded: Arc<Mutex<Vec<RecordedRequest>>>,
    /// Set the optional auth-key check.
    auth_check: Arc<Mutex<Option<AuthCheck>>>,
    /// Set whether the next `getValue` answers with an invalid session.
    invalid_session_once: Arc<Mutex<bool>>,
    /// Set the HTTP status that a `logOut` request answers, if any.
    logout_status: Arc<Mutex<Option<u16>>>,
}

/// Hold the credential that the fake modem checks on every request.
#[derive(Debug, Clone)]
struct AuthCheck {
    /// Set the login user.
    user: String,
    /// Set the login password.
    password: String,
    /// Set the server nonce that a successful login issues.
    server_nonce: String,
}

impl AuthCheck {
    /// Return whether the request carries the auth key of this credential.
    fn accepts(&self, method: &str, request: &Value) -> bool {
        let Some(request_id) = request.pointer("/request/id").and_then(Value::as_i64) else {
            return false;
        };
        let Some(cnonce) = request.pointer("/request/cnonce").and_then(Value::as_u64) else {
            return false;
        };
        let Some(auth_key) = request.pointer("/request/auth-key").and_then(Value::as_str) else {
            return false;
        };
        let nonce = if method == "logIn" {
            ""
        } else {
            self.server_nonce.as_str()
        };
        let password_hash = sha512_hex(&self.password);
        let credential = credential_sha512(&self.user, nonce, &password_hash);
        auth_key_sha512(&credential, request_id, cnonce) == auth_key
    }
}

/// Return the server nonce that the login fixture issues.
fn server_nonce() -> String {
    serde_json::from_str::<Value>(LOGIN_SUCCESS)
        .ok()
        .and_then(|value| {
            value
                .pointer("/reply/actions/0/callbacks/0/parameters/nonce")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

/// Hold one running fake modem.
#[derive(Debug)]
pub struct FakeModem {
    /// Set the bound loopback address.
    address: SocketAddr,
    /// Share the mode and the recording with the server.
    shared: Shared,
    /// Hold the server task while it runs.
    server: Option<JoinHandle<()>>,
}

impl FakeModem {
    /// Start the fake modem on an ephemeral loopback port.
    ///
    /// # Errors
    ///
    /// Return the loopback bind error or the local address error.
    pub async fn start() -> Result<Self, std::io::Error> {
        let listener = TcpListener::bind(LOOPBACK).await?;
        let address = listener.local_addr()?;
        let shared = Shared::default();
        let router = Router::new()
            .route(REQUEST_PATH, post(handle))
            .route(LOG_PATH, get(handle_log))
            .with_state(shared.clone());
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        Ok(Self {
            address,
            shared,
            server: Some(server),
        })
    }

    /// Return the base URL, such as `http://127.0.0.1:PORT`.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// Return every request recorded so far.
    pub async fn recording(&self) -> Vec<RecordedRequest> {
        tokio::task::yield_now().await;
        lock(&self.shared.recorded).clone()
    }

    /// Switch the fake modem into one behaviour mode.
    pub fn set_mode(&mut self, mode: Mode) {
        *lock(&self.shared.mode) = mode;
        if mode != Mode::Refused {
            return;
        }
        if let Some(server) = self.server.take() {
            server.abort();
        }
    }

    /// Set the reply body for a `logIn` action.
    pub fn set_login_reply(&mut self, fixture: Fixture) {
        *lock(&self.shared.login_reply) = fixture;
    }

    /// Override the fallback reply body for a `getValue` action.
    ///
    /// The fallback answers every `getValue` xpath that has no mapping. The
    /// default is [`Fixture::XpathValue`].
    pub fn set_get_reply(&mut self, fixture: Fixture) {
        *lock(&self.shared.default_get_reply) = Some(fixture);
    }

    /// Set the reply body for one `getValue` xpath.
    ///
    /// A mapped xpath wins over the fallback set by [`Self::set_get_reply`].
    /// The xpath is the percent-decoded string that the client sends.
    pub fn set_get_reply_for(&mut self, xpath: &str, fixture: Fixture) {
        lock(&self.shared.get_replies).insert(xpath.to_owned(), fixture);
    }

    /// Override the reply action for one write method and xpath.
    ///
    /// The override answers the sent action of that method and xpath with the
    /// first reply action of `fixture`, so a test can force a failure. Every
    /// other write action answers with a synthesized success ack.
    #[expect(
        clippy::too_many_arguments,
        reason = "the three arguments name the override key and its reply"
    )]
    pub fn set_write_reply_for(&mut self, method: &str, xpath: &str, fixture: Fixture) {
        lock(&self.shared.write_replies).insert((method.to_owned(), xpath.to_owned()), fixture);
    }

    /// Answer the next `getValue` with the invalid-session fixture.
    ///
    /// The reply is one-shot, so the re-login and the retried read reach the
    /// normal `getValue` reply.
    pub fn set_invalid_session_once(&mut self) {
        *lock(&self.shared.invalid_session_once) = true;
    }

    /// Answer one `logOut` request with the given HTTP status.
    ///
    /// The request is still recorded, so a test can prove it was sent. The
    /// status applies only to `logOut`; every other method answers normally.
    pub fn set_logout_status(&mut self, status: u16) {
        *lock(&self.shared.logout_status) = Some(status);
    }

    /// Require every request to carry the auth key of this credential.
    ///
    /// A request whose `auth-key` does not match the SHA512 formula is
    /// rejected with HTTP 401. A request without a readable auth key is
    /// rejected the same way.
    pub fn require_valid_auth_key(&mut self, user: &str, password: &str) {
        *lock(&self.shared.auth_check) = Some(AuthCheck {
            user: user.to_owned(),
            password: password.to_owned(),
            server_nonce: server_nonce(),
        });
    }
}

impl Drop for FakeModem {
    fn drop(&mut self) {
        if let Some(server) = self.server.take() {
            server.abort();
        }
    }
}

/// Lock one mutex and recover from a poisoned lock.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Answer one legacy request.
async fn handle(State(shared): State<Shared>, body: Bytes) -> Response {
    let mode = *lock(&shared.mode);
    match mode {
        Mode::Status500 => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        Mode::InvalidJson => return (StatusCode::OK, "not json").into_response(),
        Mode::NonUtf8 => return non_utf8_reply(),
        Mode::Timeout => return std::future::pending::<Response>().await,
        Mode::Normal | Mode::Refused => {}
    }
    let Some(record) = parse_request(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let auth_check = lock(&shared.auth_check).clone();
    if let Some(check) = auth_check
        && !check.accepts(&record.method, &record.request)
    {
        record_request(&shared, record);
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let logout_status = if record.method == "logOut" {
        *lock(&shared.logout_status)
    } else {
        None
    };
    if let Some(status) = logout_status {
        record_request(&shared, record);
        return StatusCode::from_u16(status)
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
            .into_response();
    }
    let Some(body) = reply_body(&shared, &record) else {
        record_request(&shared, record);
        return StatusCode::BAD_REQUEST.into_response();
    };
    record_request(&shared, record);
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        body,
    )
        .into_response()
}

/// Answer the vendor log download with the fixture's `log_text`.
async fn handle_log() -> Response {
    let text = serde_json::from_str::<Value>(CLI_SYSTEM_LOGS)
        .ok()
        .and_then(|value| {
            value
                .get("log_text")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    (StatusCode::OK, [(header::CONTENT_TYPE, "text/plain")], text).into_response()
}

/// Reply with a JSON body that holds one `0xff` byte.
fn non_utf8_reply() -> Response {
    let mut body = b"{\"reply\":{\"result\":\"".to_vec();
    body.push(0xff);
    body.extend_from_slice(b"\"}}");
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        body,
    )
        .into_response()
}

/// Parse the form body into one recorded request, or return `None`.
fn parse_request(body: &[u8]) -> Option<RecordedRequest> {
    let text = std::str::from_utf8(body).ok()?;
    let decoded = form_field(text, "req")?;
    let request: Value = serde_json::from_str(&decoded).ok()?;
    let actions = request.pointer("/request/actions")?.as_array()?;
    let first = actions.first()?;
    let method = first.get("method")?.as_str()?.to_owned();
    let xpath = first
        .get("xpath")
        .and_then(Value::as_str)
        .map(percent_decode);
    let methods = actions
        .iter()
        .filter_map(|action| action.get("method").and_then(Value::as_str))
        .map(str::to_owned)
        .collect();
    let xpaths = actions
        .iter()
        .filter_map(|action| action.get("xpath").and_then(Value::as_str))
        .map(percent_decode)
        .collect();
    Some(RecordedRequest {
        method,
        xpath,
        methods,
        xpaths,
        action_count: actions.len(),
        request,
    })
}

/// Append one decoded request to the recording.
fn record_request(shared: &Shared, record: RecordedRequest) {
    lock(&shared.recorded).push(record);
}

/// Return whether this request is the armed invalid-session read, and disarm it.
fn take_invalid_session(shared: &Shared, method: &str) -> bool {
    let mut armed = lock(&shared.invalid_session_once);
    let take = *armed && method == "getValue";
    if take {
        *armed = false;
    }
    take
}

/// Select the reply body for one decoded request.
///
/// A single-`getValue` request answers with the mapped fixture body unchanged,
/// so the byte-level harness tests keep their exact reply. A multi-action read
/// is answered one sent action at a time, so each action keeps its own xpath
/// and value.
fn reply_body(shared: &Shared, record: &RecordedRequest) -> Option<String> {
    match record.method.as_str() {
        "logIn" => Some((*lock(&shared.login_reply)).body().to_owned()),
        "logOut" => Some(Fixture::LoggedOut.body().to_owned()),
        "getValue" => get_value_body(shared, &record.request),
        "getVendorLogDownloadURI" => Some(Fixture::CliSystemLogs.body().to_owned()),
        method if is_write_method(method) => write_body(shared, &record.request),
        _ => None,
    }
}

/// Return whether one method is a write or an RPC that a write leaf sends.
///
/// The methods mirror the oracle's raw tools (`cli.py:376-462`) and the RPC
/// list that `rpc --help` names (`cli.py:426-430`).
fn is_write_method(method: &str) -> bool {
    matches!(
        method,
        "setValue"
            | "addChild"
            | "deleteChild"
            | "reboot"
            | "reinitialize"
            | "changeClearPassword"
            | "ping"
            | "pingCancel"
            | "traceRoute"
            | "nslookup"
            | "arping"
            | "scanWifi"
            | "DhcpServerList"
            | "restoreNodes"
            | "tcpdump"
            | "startWPS"
            | "generatePinCode"
            | "speedTestClient"
            | "SpeedTestGetServersList"
            | "restartConnection"
            | "testPhones"
    )
}

/// Build the write reply with one outcome per sent action.
fn write_body(shared: &Shared, request: &Value) -> Option<String> {
    let actions = request.pointer("/request/actions")?.as_array()?;
    let reply_actions = actions
        .iter()
        .enumerate()
        .map(|(index, action)| write_reply_action(shared, index, action))
        .collect::<Vec<Value>>();
    let failed = reply_actions.iter().any(has_action_error);
    let (code, description) = if failed {
        (16_777_236, "XMO_REQUEST_ACTION_ERR")
    } else {
        (16_777_216, "XMO_REQUEST_NO_ERR")
    };
    Some(
        json!({
            "reply": {
                "uid": 0,
                "id": 1,
                "error": {"code": code, "description": description},
                "actions": reply_actions,
                "events": [],
            }
        })
        .to_string(),
    )
}

/// Build one reply action, from its override or from the generic success ack.
fn write_reply_action(shared: &Shared, index: usize, action: &Value) -> Value {
    let method = action
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let xpath = action_xpath(action);
    let key = (method.to_owned(), xpath.clone().unwrap_or_default());
    let override_reply = lock(&shared.write_replies)
        .get(&key)
        .copied()
        .and_then(|fixture| fixture_action(index, fixture, xpath.as_deref()));
    override_reply.unwrap_or_else(|| {
        json!({
            "uid": index + 1,
            "id": index,
            "error": {"code": 16_777_238, "description": "XMO_NO_ERR"},
            "callbacks": [],
        })
    })
}

/// Build one reply action from the first action of an override fixture.
fn fixture_action(index: usize, fixture: Fixture, xpath: Option<&str>) -> Option<Value> {
    let body: Value = serde_json::from_str(fixture.body()).ok()?;
    let candidates = body.pointer("/reply/actions").and_then(Value::as_array)?;
    let template = xpath
        .and_then(|xpath| {
            candidates
                .iter()
                .find(|candidate| action_xpath(candidate).as_deref() == Some(xpath))
        })
        .or_else(|| candidates.first())?;
    let mut chosen = template.clone();
    if let Value::Object(object) = &mut chosen {
        object.insert("id".to_owned(), Value::from(index));
    }
    Some(chosen)
}

/// Return whether one reply action carries an action-level error.
fn has_action_error(action: &Value) -> bool {
    action
        .get("error")
        .and_then(|error| error.get("code"))
        .and_then(Value::as_i64)
        .is_some_and(|code| code != 16_777_238)
}

/// Build the `getValue` reply for one request.
///
/// The invalid-session fixture and every single-action request answer with a
/// fixture body unchanged. A multi-action request is rebuilt from one fixture
/// per sent xpath, so the reply length always matches the batch.
fn get_value_body(shared: &Shared, request: &Value) -> Option<String> {
    if take_invalid_session(shared, "getValue") {
        return Some(Fixture::LoginInvalidSession.body().to_owned());
    }
    let actions = request.pointer("/request/actions")?.as_array()?;
    if actions.len() <= 1 {
        let xpath = actions.first().and_then(action_xpath);
        return Some(
            get_value_fixture(shared, xpath.as_deref())
                .body()
                .to_owned(),
        );
    }
    let reply_actions = actions
        .iter()
        .enumerate()
        .map(|(index, action)| reply_action(index, action, shared))
        .collect::<Option<Vec<Value>>>()?;
    Some(
        json!({
            "reply": {
                "uid": 0,
                "id": 1,
                "error": {"code": 16_777_216, "description": "XMO_REQUEST_NO_ERR"},
                "actions": reply_actions,
                "events": [],
            }
        })
        .to_string(),
    )
}

/// Build one reply action from the fixture that answers its sent xpath.
///
/// A fixture whose callback xpath matches the sent xpath wins, so a multi-action
/// fixture answers each xpath with its own value. Otherwise the action at the
/// same position (or the first action) answers, which keeps a single action
/// fixture and a failed default action intact.
fn reply_action(index: usize, action: &Value, shared: &Shared) -> Option<Value> {
    let xpath = action_xpath(action);
    let fixture = get_value_fixture(shared, xpath.as_deref());
    let body: Value = serde_json::from_str(fixture.body()).ok()?;
    let candidates = body.pointer("/reply/actions").and_then(Value::as_array)?;
    let template = xpath
        .as_deref()
        .and_then(|xpath| {
            candidates
                .iter()
                .find(|candidate| action_xpath(candidate).as_deref() == Some(xpath))
        })
        .or_else(|| candidates.get(index))
        .or_else(|| candidates.first())?;
    let mut chosen = template.clone();
    if let Value::Object(object) = &mut chosen {
        object.insert("id".to_owned(), Value::from(index));
    }
    Some(chosen)
}

/// Return the percent-decoded xpath of one action, if it has one.
fn action_xpath(action: &Value) -> Option<String> {
    action
        .get("xpath")
        .and_then(Value::as_str)
        .map(percent_decode)
}

/// Select the reply fixture for one `getValue` action.
fn get_value_fixture(shared: &Shared, xpath: Option<&str>) -> Fixture {
    let mapped = xpath.and_then(|xpath| lock(&shared.get_replies).get(xpath).copied());
    mapped
        .or(*lock(&shared.default_get_reply))
        .unwrap_or(Fixture::XpathValue)
}

/// Return the value of one form field.
fn form_field(body: &str, name: &str) -> Option<String> {
    body.split('&').find_map(|pair| {
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        (percent_decode(key) == name).then(|| percent_decode(value))
    })
}

/// Percent-decode one form component, turning `+` into a space.
fn percent_decode(input: &str) -> String {
    let source = input.as_bytes();
    let mut decoded = Vec::with_capacity(source.len());
    let mut index = 0;
    while index < source.len() {
        match source.get(index) {
            Some(b'%') => {
                let high = source.get(index + 1).copied().and_then(hex_value);
                let low = source.get(index + 2).copied().and_then(hex_value);
                if let (Some(high), Some(low)) = (high, low) {
                    decoded.push((high << 4) | low);
                    index += 3;
                } else {
                    decoded.push(b'%');
                    index += 1;
                }
            }
            Some(b'+') => {
                decoded.push(b' ');
                index += 1;
            }
            Some(byte) => {
                decoded.push(*byte);
                index += 1;
            }
            None => break,
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// Return the value of one hexadecimal digit.
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

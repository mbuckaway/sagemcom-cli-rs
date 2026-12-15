// SPDX-License-Identifier: MIT

//! Implement the read surface: the summary leaves (`status`, `info`, `hosts`,
//! `wan`), the group reads (`fiber`, `lan`, `wifi`, `dhcp`, `portfw`, `dmz`,
//! `upnp`, `firewall`, `ddns`, `diag`, `system`), and the raw tools (`get`,
//! `tree`, `describe`, `commands`, `paths`).
//!
//! Each handler opens one cached session, performs the oracle's read(s), then
//! projects the reply into the oracle row shape (`cli.py:272-1710`). The
//! leaves that print an oracle wire object read through the raw seam, so their
//! inner keys stay as the wire spells them; a typed summary keeps the model's
//! field names.
//!
//! The raw write tools (`set`, `add`, `delete`, `rpc`, `batch`) share one gate:
//! a `--dry-run` previews the actions without opening a session, a destructive
//! action without `--yes` returns the confirmation error, and every other run
//! sends one action batch (`cli.py:129-146,376-462`).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use clap::CommandFactory;
use sagemcom_api::{
    Action, ActionOutcome, ApiError, Client, Device, ReqwestTransport, RouterError, WanStatus,
    decamelize_action_value,
};
use serde_json::{Map, Value, json};

use crate::cache::SessionCache;
use crate::cli::{
    BuiltClient, Cli, CliError, RunContext, RunOutput, ValueKind, build_client, clear_cache,
    clears_cache, finish, save_session,
};
use crate::daemon_client::{DaemonClient, DaemonError};
use crate::output;

/// Set the aggregate device-information xpath (`cli.py:531,572`).
const DEVICE_INFO_XPATH: &str = "Device/DeviceInfo";
/// Set the WAN `IP_DATA` interface xpath (`cli.py:881`).
const WAN_XPATH: &str = r#"Device/IP/Interfaces/Interface[Alias="IP_DATA"]"#;
/// Set the optical interface xpath (`cli.py:524,924`).
const OPTICAL_XPATH: &str = r#"Device/Optical/Interfaces/Interface[@uid="1"]"#;
/// Set the Wi-Fi SSID container xpath (`cli.py:526`).
const SSIDS_XPATH: &str = "Device/WiFi/SSIDs";
/// Set the host container xpath (`cli.py:528,595`).
const HOSTS_XPATH: &str = "Device/Hosts/Hosts";
/// Set the G.988 optical management xpath (`cli.py:924`).
const G988_XPATH: &str = "Device/Optical/G988";
/// Set the LAN IPv4 address xpath (`cli.py:977`).
const LAN_IPV4_XPATH: &str = r#"Device/IP/Interfaces/Interface[Alias="IP_BR_LAN"]/IPv4Addresses"#;
/// Set the default DHCP pool xpath (`cli.py:959`).
const POOL_XPATH: &str = r#"Device/DHCPv4/Server/Pools/Pool[Alias="DEFAULT_POOL"]"#;
/// Set the DHCP server enable xpath (`cli.py:978`).
const DHCP_ENABLE_XPATH: &str = "Device/DHCPv4/Server/Enable";
/// Set the DNS container xpath (`cli.py:1339`).
const DNS_XPATH: &str = "Device/DNS";
/// Set the DNS forwarding entry container xpath.
const DNS_FORWARDINGS_XPATH: &str = "Device/DNS/Relay/Forwardings/Forwarding";
/// Set the maximum length of the forwarding server leaf.
const FORWARD_SERVER_MAX_LEN: usize = 45;
/// Set the time container xpath (`cli.py:1445`).
const TIME_XPATH: &str = "Device/Time";
/// Set the first valid NTP server number.
const NTP_SERVER_MIN: u32 = 1;
/// Set the last valid NTP server number.
const NTP_SERVER_MAX: u32 = 5;
/// Set the voice services xpath (`cli.py:1452`).
const VOICE_XPATH: &str = "Device/Services/VoiceServices";
/// Set the USB container xpath (`cli.py:1471`).
const USB_XPATH: &str = "Device/USB";
/// Set the LED power-saving xpath (`cli.py:1481`).
const LED_POWER_SAVING_XPATH: &str = "Device/Managers/Led/LedPowerSaving";
/// Set the LED power-saving mode xpath (`cli.py:1482`).
const LED_MODE_XPATH: &str = "Device/Managers/Led/LedPowerSavingMode";
/// Set the Wi-Fi SSID container xpath (`cli.py:690`).
const WIFI_SSIDS_XPATH: &str = "Device/WiFi/SSIDs";
/// Set the Wi-Fi access-point container xpath (`cli.py:690`).
const WIFI_APS_XPATH: &str = "Device/WiFi/AccessPoints";
/// Set the Wi-Fi radio container xpath (`cli.py:690`).
const WIFI_RADIOS_XPATH: &str = "Device/WiFi/Radios";
/// Set the last neighbor-scan payload xpath (`cli.py:866`).
const WIFI_NEIGHBORS_XPATH: &str = "Device/WiFi/NeighboringWiFiDiagnostic";
/// Set the band-steering container xpath.
const BAND_STEERING_XPATH: &str = "Device/WiFi/BandSteering";
/// Set the accepted guard-interval wire values.
const GUARD_INTERVALS: [&str; 9] = [
    "400NSEC",
    "800NSEC",
    "1XLTF_0_8US",
    "1XLTF_1_6US",
    "2XLTF_0_8US",
    "2XLTF_1_6US",
    "4XLTF_0_8US",
    "4XLTF_3_2US",
    "AUTO",
];
/// Set the accepted preamble wire values.
const PREAMBLE_TYPES: [&str; 3] = ["SHORT", "LONG", "AUTO"];
/// Map each extension-channel CLI name to its wire value.
const EXTENSION_CHANNELS: [(&str, &str); 3] = [
    ("auto", "AUTO"),
    ("above", "ABOVECONTROLCHANNEL"),
    ("below", "BELOWCONTROLCHANNEL"),
];
/// Set the accepted MAC-filtering modes.
const MAC_FILTER_MODES: [&str; 3] = ["DISABLED", "BLACKLIST", "WHITELIST"];
/// Set the NAT port-mapping container xpath (`cli.py:1120`).
const PORT_MAPPINGS_XPATH: &str = "Device/NAT/PortMappings";
/// Set the DMZ port-mapping xpath (`cli.py:1234`).
const DMZ_XPATH: &str = r#"Device/NAT/PortMappings/PortMapping[Service="DMZ"]"#;
/// Set the `UPnP` device xpath (`cli.py:1414`).
const UPNP_DEVICE_XPATH: &str = "Device/UPnP/Device";
/// Set the firewall container xpath (`cli.py:1284`).
const FIREWALL_XPATH: &str = "Device/Firewall";
/// Set the dynamic DNS container xpath (`cli.py:1356`).
const DDNS_XPATH: &str = "Device/Services/DynamicDNS";
/// Set the ARP table container xpath (`cli.py:1587`).
const ARP_XPATH: &str = "Device/ARP/ArpTables";
/// Set the speed-test diagnostics xpath (`cli.py:1608`).
const SPEED_TEST_XPATH: &str = "Device/IP/Diagnostics/SpeedTest";
/// Set the user-account container xpath (`cli.py:1694`).
const ACCOUNTS_XPATH: &str = "Device/UserAccounts";
/// Set the octet count of one MAC address (`cli.py:202`).
const MAC_OCTETS: usize = 6;
/// Set the digit count of one MAC octet (`cli.py:202`).
const MAC_OCTET_DIGITS: usize = 2;
/// Cap the ids that a list summary shows at the oracle's 50 (`output.py:158`).
const MAX_IDS: usize = 50;
/// Set the radio keys that the `wifi radios` row keeps (`cli.py:769-785`).
const RADIO_KEYS: [&str; 14] = [
    "Alias",
    "Enable",
    "Status",
    "OperatingFrequencyBand",
    "OperatingStandards",
    "Channel",
    "AutoChannelEnable",
    "OperatingChannelBandwidth",
    "CurrentOperatingChannelBandwidth",
    "ChannelsInUse",
    "PossibleChannels",
    "TransmitPower",
    "MaxBitRate",
    "RegulatoryDomain",
];
/// Set the firewall config keys that the `firewall show` row keeps
/// (`cli.py:1288-1295`).
const FIREWALL_KEYS: [&str; 6] = [
    "Enable",
    "Config",
    "AdvancedLevel",
    "Type",
    "PortScanDetection",
    "BlockFragmentedIPPackets",
];

/// List the DHCP pool keys that the `lan` row keeps (`cli.py:961-972`).
const POOL_KEYS: [&str; 10] = [
    "Enable",
    "Status",
    "IPInterface",
    "MinAddress",
    "MaxAddress",
    "SubnetMask",
    "IPRouters",
    "DNSServers",
    "DomainName",
    "LeaseTime",
];

/// Map each voice-line output key to its decamelized source key
/// (`cli.py:1458`).
const VOICE_LINE_FIELDS: [(&str, &str); 5] = [
    ("uid", "uid"),
    ("Enable", "enable"),
    ("Status", "status"),
    ("DirectoryNumber", "directory_number"),
    ("CallState", "call_state"),
];

/// Hold one open session and the cache warning that it produced.
struct Session {
    /// Hold the authenticated client.
    client: Client<ReqwestTransport>,
    /// Hold the session cache, or `None` when the cache is disabled.
    cache: Option<SessionCache>,
    /// Hold the warnings collected before the first read.
    warnings: Vec<String>,
}

impl Session {
    /// Build the client and log in when no cached session is present.
    ///
    /// # Errors
    ///
    /// Return the client-build error or the login error.
    async fn open(context: &RunContext<'_>) -> Result<Self, CliError> {
        let BuiltClient {
            mut client,
            cache,
            warning,
        } = build_client(context.global, context.resolved)?;
        if !client.is_logged_in() {
            client.login().await?;
        }
        Ok(Self {
            client,
            cache,
            warnings: warning.into_iter().collect(),
        })
    }

    /// Read one xpath and return the value.
    ///
    /// # Errors
    ///
    /// Return the mapped API error; a session error also clears the cache.
    async fn read_one(&mut self, xpath: &str) -> Result<Value, CliError> {
        match self.client.get_value_by_xpath(xpath).await {
            Ok(value) => Ok(value),
            Err(error) => Err(self.fail(error)),
        }
    }

    /// Read several xpaths in one request and return their outcomes.
    ///
    /// # Errors
    ///
    /// Return the mapped API error; a session error also clears the cache.
    async fn read_many(
        &mut self,
        xpaths: &[(String, String)],
        raise_on_error: bool,
    ) -> Result<Vec<(String, Option<Value>)>, CliError> {
        match self.client.get_many(xpaths, raise_on_error).await {
            Ok(values) => Ok(values),
            Err(error) => Err(self.fail(error)),
        }
    }

    /// Read one xpath through the batch path, so the reply keeps the wire
    /// keys exactly like the oracle's `client().get` (`client.py:302-303`).
    ///
    /// # Errors
    ///
    /// Return the mapped API error; a session error also clears the cache.
    async fn read_wire_one(&mut self, xpath: &str) -> Result<Value, CliError> {
        let values = self
            .read_many(&[("value".to_owned(), xpath.to_owned())], true)
            .await?;
        Ok(values
            .into_iter()
            .next()
            .and_then(|(_, value)| value)
            .unwrap_or(Value::Null))
    }

    /// Read the host table through the raw action primitive, asking for the
    /// interface capability that the oracle sends (`cli.py:594-598`).
    ///
    /// # Errors
    ///
    /// Return the mapped API error; a session error also clears the cache.
    async fn read_hosts_wire(&mut self) -> Result<Value, CliError> {
        let action = Action::get_value_with_options(HOSTS_XPATH, Some(hosts_read_options()));
        let mut outcomes = match self.client.execute_actions(vec![action]).await {
            Ok(outcomes) => outcomes,
            Err(error) => return Err(self.fail(error)),
        };
        let Some(outcome) = outcomes.pop() else {
            return Err(CliError::Api(ApiError::Protocol(
                "expected one getValue outcome".to_owned(),
            )));
        };
        if !outcome.ok {
            return Err(CliError::Api(action_error(&outcome)));
        }
        Ok(outcome.value.unwrap_or(Value::Null))
    }

    /// Read the host table through the typed accessor.
    ///
    /// # Errors
    ///
    /// Return the mapped API error; a session error also clears the cache.
    async fn hosts(&mut self, active_only: bool) -> Result<Vec<Device>, CliError> {
        match self.client.get_hosts(active_only).await {
            Ok(hosts) => Ok(hosts),
            Err(error) => Err(self.fail(error)),
        }
    }

    /// Read the typed WAN status.
    ///
    /// # Errors
    ///
    /// Return the mapped API error; a session error also clears the cache.
    async fn wan_status(&mut self) -> Result<WanStatus, CliError> {
        match self.client.get_wan_status().await {
            Ok(wan) => Ok(wan),
            Err(error) => Err(self.fail(error)),
        }
    }

    /// Read the vendor log text.
    ///
    /// # Errors
    ///
    /// Return the mapped API error; a session error also clears the cache.
    async fn logs(&mut self) -> Result<String, CliError> {
        match self.client.get_logs().await {
            Ok(text) => Ok(text),
            Err(error) => Err(self.fail(error)),
        }
    }

    /// Save the session and render raw text with one trailing newline
    /// (`cli.py:1689`).
    fn render_text(self, mut text: String) -> RunOutput {
        let mut warnings = self.warnings;
        warnings.extend(save_session(
            self.cache.as_ref(),
            self.client.session_state(),
        ));
        if !text.ends_with('\n') {
            text.push('\n');
        }
        RunOutput {
            text,
            warnings,
            exit_code: 0,
        }
    }

    /// Map one read failure to the CLI error and clear an unusable cache.
    fn fail(&self, error: ApiError) -> CliError {
        if clears_cache(&error) {
            let _ = clear_cache(self.cache.as_ref());
        }
        CliError::Api(error)
    }

    /// Save the session and render one projected row.
    ///
    /// # Errors
    ///
    /// Return the output pipeline error.
    fn render(self, context: &RunContext<'_>, row: &Value) -> Result<RunOutput, CliError> {
        let mut warnings = self.warnings;
        warnings.extend(save_session(
            self.cache.as_ref(),
            self.client.session_state(),
        ));
        finish(row, warnings, context.options)
    }
}

/// Build the `status` read pairs in the oracle's request order
/// (`cli.py:521-528`).
fn status_xpaths() -> Vec<(String, String)> {
    [
        ("info", DEVICE_INFO_XPATH),
        ("wan", WAN_XPATH),
        ("optical", OPTICAL_XPATH),
        ("ssids", SSIDS_XPATH),
        ("hosts", HOSTS_XPATH),
    ]
    .into_iter()
    .map(|(key, xpath)| (key.to_owned(), xpath.to_owned()))
    .collect()
}

/// Run the `status` summary (`cli.py:515-555`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_status(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let values = session.read_many(&status_xpaths(), false).await?;
    let row = status_row(&values);
    session.render(context, &row)
}

/// Run `info [--processes]` (`cli.py:570-589`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_info(
    context: &RunContext<'_>,
    processes: bool,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let info = session.read_wire_one(DEVICE_INFO_XPATH).await?;
    let row = info_row(&info, processes);
    session.render(context, &row)
}

/// Run `hosts [-a] [--raw]` (`cli.py:591-615`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_hosts(
    context: &RunContext<'_>,
    all: bool,
    raw: bool,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let row = if raw {
        let hosts = session.read_hosts_wire().await?;
        Value::Array(raw_host_rows(&hosts, all))
    } else {
        let hosts = session.hosts(!all).await?;
        Value::Array(hosts.iter().map(host_row).collect())
    };
    session.render(context, &row)
}

/// Run `wan [--raw]`, reusing the typed WAN read for the summary
/// (`cli.py:880-918`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_wan(context: &RunContext<'_>, raw: bool) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let row = if raw {
        session.read_wire_one(WAN_XPATH).await?
    } else {
        wan_row(&session.wan_status().await?)
    };
    session.render(context, &row)
}

/// Run `fiber` (`cli.py:920-949`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_fiber(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let values = session
        .read_many(
            &[
                ("o".to_owned(), OPTICAL_XPATH.to_owned()),
                ("g".to_owned(), G988_XPATH.to_owned()),
            ],
            false,
        )
        .await?;
    let row = fiber_row(value(&values, "o"), value(&values, "g"));
    session.render(context, &row)
}

/// Run `lan` (`cli.py:974-997`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_lan(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let values = session
        .read_many(
            &[
                ("lan".to_owned(), LAN_IPV4_XPATH.to_owned()),
                ("pool".to_owned(), POOL_XPATH.to_owned()),
                ("dhcp".to_owned(), DHCP_ENABLE_XPATH.to_owned()),
            ],
            true,
        )
        .await?;
    let row = lan_row(
        value(&values, "lan"),
        value(&values, "pool"),
        value(&values, "dhcp"),
    );
    session.render(context, &row)
}

/// Run `dns` (`cli.py:1337-1355`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_dns(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let dns = session.read_wire_one(DNS_XPATH).await?;
    let row = dns_row(&dns);
    session.render(context, &row)
}

/// Run `dns set [OPTIONS]`.
///
/// `--forward-remove` sends `deleteChild`, so the write gate asks for `--yes`
/// unless the run previews with `--dry-run`.
///
/// # Errors
///
/// Return the usage, client-build, login, confirmation, write or pipeline
/// error.
pub(crate) async fn run_dns_set(
    context: &RunContext<'_>,
    options: &DnsSetOptions,
) -> Result<RunOutput, CliError> {
    let actions = dns_set_actions(options)?;
    if actions.is_empty() {
        return Err(nothing_to_change());
    }
    Session::write(
        context,
        actions,
        WriteGate::from_context(context, "dns set"),
    )
    .await
}

/// Run `time` (`cli.py:1443-1449`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_time(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let time = session.read_wire_one(TIME_XPATH).await?;
    let row = Value::Object(scalars(&time));
    session.render(context, &row)
}

/// Run `time set [OPTIONS]`.
///
/// # Errors
///
/// Return the usage, client-build, login, write or pipeline error.
pub(crate) async fn run_time_set(
    context: &RunContext<'_>,
    options: &TimeSetOptions,
) -> Result<RunOutput, CliError> {
    let actions = time_set_actions(options)?;
    if actions.is_empty() {
        return Err(nothing_to_change());
    }
    Session::write(
        context,
        actions,
        WriteGate::from_context(context, "time set"),
    )
    .await
}

/// Run `voice` (`cli.py:1450-1468`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_voice(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let voice = unwrap_single(session.read_one(VOICE_XPATH).await?);
    let row = voice_row(&voice);
    session.render(context, &row)
}

/// Run `usb` (`cli.py:1469-1475`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_usb(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let value = session.read_wire_one(USB_XPATH).await?;
    session.render(context, &value)
}

/// Run the read form of `leds` (`cli.py:1476-1490`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_leds(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let values = session
        .read_many(
            &[
                ("power_saving".to_owned(), LED_POWER_SAVING_XPATH.to_owned()),
                ("mode".to_owned(), LED_MODE_XPATH.to_owned()),
            ],
            true,
        )
        .await?;
    let row = leds_row(value(&values, "power_saving"), value(&values, "mode"));
    session.render(context, &row)
}

/// Run the write form of `leds on|off` (`cli.py:1493`).
///
/// `off` dims the LEDs, so it turns power saving on; `on` turns it off. The
/// write is not destructive, so it needs no `--yes`.
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_leds_set(
    context: &RunContext<'_>,
    power_saving: bool,
) -> Result<RunOutput, CliError> {
    Session::write(
        context,
        vec![leds_set_action(power_saving)],
        WriteGate::from_context(context, "leds"),
    )
    .await
}

/// Build the `LedPowerSaving` action of `leds on|off` (`cli.py:1493`).
fn leds_set_action(power_saving: bool) -> Action {
    Action::set_value(LED_POWER_SAVING_XPATH, Value::Bool(power_saving))
}

/// Read one named value from a `get_many` result.
fn value<'a>(values: &'a [(String, Option<Value>)], key: &str) -> Option<&'a Value> {
    values
        .iter()
        .find(|(name, _)| name == key)
        .and_then(|(_, value)| value.as_ref())
}

/// Return the object view of one optional value.
fn object(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

/// Read one object field.
fn field<'a>(object: Option<&'a Map<String, Value>>, key: &str) -> Option<&'a Value> {
    object.and_then(|object| object.get(key))
}

/// Read one object field, or return null.
fn field_value(object: Option<&Map<String, Value>>, key: &str) -> Value {
    field(object, key).cloned().unwrap_or(Value::Null)
}

/// Return one value as a list, mirroring the oracle's `as_list`
/// (`cli.py:160-163`).
fn list(value: Option<&Value>) -> Vec<&Value> {
    match value {
        Some(Value::Array(items)) => items.iter().collect(),
        Some(Value::Null) | None => Vec::new(),
        Some(item) => vec![item],
    }
}

/// Return whether one value is truthy the way Python's `bool` is.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(object) => !object.is_empty(),
    }
}

/// Strip the single `{LeafName: value}` wrapper of one `getValue` result
/// (`client.py:343-347`).
pub(crate) fn unwrap_single(value: Value) -> Value {
    match value {
        Value::Object(object) if object.len() == 1 => object
            .into_iter()
            .next()
            .map_or(Value::Null, |(_, value)| value),
        other => other,
    }
}

/// Keep the scalar entries of one object, mirroring `scalars`
/// (`cli.py:166-168`).
fn scalars(value: &Value) -> Map<String, Value> {
    match value {
        Value::Object(object) => object
            .iter()
            .filter(|(_, value)| !value.is_object() && !value.is_array())
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        _ => Map::new(),
    }
}

/// Project one status summary (`cli.py:529-555`).
fn status_row(values: &[(String, Option<Value>)]) -> Value {
    let info = object(value(values, "info"));
    let optical = object(value(values, "optical"));
    let wifi = list(value(values, "ssids"))
        .into_iter()
        .map(wifi_row)
        .collect::<Vec<Value>>();
    let hosts = list(value(values, "hosts"));
    let active = hosts
        .iter()
        .filter(|host| {
            host.as_object()
                .and_then(|host| host.get("Active"))
                .is_some_and(is_truthy)
        })
        .count();
    let temperatures = field(info, "TemperatureStatus")
        .and_then(|status| status.get("TemperatureSensors"))
        .and_then(Value::as_array)
        .and_then(|sensors| sensors.first())
        .and_then(|sensor| sensor.get("Value"))
        .cloned()
        .unwrap_or(Value::Null);
    json!({
        "model": field_value(info, "ModelName"),
        "fw": field_value(info, "SoftwareVersion"),
        "serial": field_value(info, "SerialNumber"),
        "uptime_s": field_value(info, "UpTime"),
        "reboots": field_value(info, "RebootCount"),
        "cpu_pct": field_value(object(field(info, "ProcessStatus")), "CPUUsage"),
        "mem_used_pct": memory_used_percent(object(field(info, "MemoryStatus"))),
        "temp_c": temperatures,
        "wan": status_wan_row(object(value(values, "wan"))),
        "fiber": status_fiber_row(optical),
        "wifi": wifi,
        "hosts_active": active,
        "hosts_known": hosts.len(),
    })
}

/// Project the WAN block of one status summary (`cli.py:534-540`).
fn status_wan_row(wan: Option<&Map<String, Value>>) -> Value {
    let first_v4 = field(wan, "IPv4Addresses")
        .and_then(Value::as_array)
        .and_then(|addresses| addresses.first());
    let prefixes = field(wan, "IPv6Prefixes")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("Prefix"))
                .filter(|prefix| is_truthy(prefix))
                .cloned()
                .collect::<Vec<Value>>()
        })
        .unwrap_or_default();
    json!({
        "status": field_value(wan, "Status"),
        "ipv4": field_value(object(first_v4), "IPAddress"),
        "gw": field_value(object(first_v4), "IPGateway"),
        "dns": field_value(object(first_v4), "Dns"),
        "ipv6_prefix": prefixes,
    })
}

/// Project the fiber block of one status summary (`cli.py:534-540`).
fn status_fiber_row(optical: Option<&Map<String, Value>>) -> Value {
    json!({
        "status": field_value(optical, "Status"),
        "rx_dbm": milli(field(optical, "OpticalSignalLevel"), 2),
        "tx_dbm": milli(field(optical, "TransmitOpticalLevel"), 2),
        "alarm": field_value(optical, "Alarm"),
    })
}

/// Project one Wi-Fi summary row (`cli.py:546-548`).
fn wifi_row(ssid: &Value) -> Value {
    let ssid = ssid.as_object();
    json!({
        "alias": field_value(ssid, "Alias"),
        "ssid": field_value(ssid, "SSID"),
        "on": field_value(ssid, "Enable"),
        "status": field_value(ssid, "Status"),
    })
}

/// Return the used memory percentage (`cli.py:541`).
fn memory_used_percent(memory: Option<&Map<String, Value>>) -> Value {
    let Some(total) = field(memory, "Total").and_then(Value::as_f64) else {
        return Value::Null;
    };
    if total == 0.0 {
        return Value::Null;
    }
    let available = field(memory, "Available")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    rounded(100.0 * (1.0 - available / total), 1)
}

/// Project one `info` row (`cli.py:572-588`).
fn info_row(info: &Value, processes: bool) -> Value {
    let mut row = scalars(info);
    row.insert(
        "MemoryStatus".to_owned(),
        info.get("MemoryStatus").cloned().unwrap_or(Value::Null),
    );
    row.insert(
        "CPUUsage".to_owned(),
        info.get("ProcessStatus")
            .and_then(|status| status.get("CPUUsage"))
            .cloned()
            .unwrap_or(Value::Null),
    );
    row.insert("Temperatures".to_owned(), temperatures(info));
    if processes {
        row.insert("Processes".to_owned(), process_rows(info));
    }
    Value::Object(row)
}

/// Project the temperature sensor values (`cli.py:578`).
fn temperatures(info: &Value) -> Value {
    let sensors = info
        .get("TemperatureStatus")
        .and_then(|status| status.get("TemperatureSensors"))
        .and_then(Value::as_array);
    sensors.map_or_else(
        || json!([]),
        |sensors| {
            Value::Array(
                sensors
                    .iter()
                    .map(|sensor| sensor.get("Value").cloned().unwrap_or(Value::Null))
                    .collect(),
            )
        },
    )
}

/// Project the process table (`cli.py:580-585`).
fn process_rows(info: &Value) -> Value {
    let processes = info
        .get("ProcessStatus")
        .and_then(|status| status.get("Processes"))
        .and_then(Value::as_array);
    processes.map_or_else(
        || json!([]),
        |processes| Value::Array(processes.iter().map(process_row).collect()),
    )
}

/// Project one process row (`cli.py:582-585`).
fn process_row(process: &Value) -> Value {
    let process = process.as_object();
    json!({
        "PID": field_value(process, "PID"),
        "Command": field_value(process, "Command"),
        "Size": field_value(process, "Size"),
        "CPUTime": field_value(process, "CPUTime"),
        "State": field_value(process, "State"),
    })
}

/// Project one host row (`cli.py:499-512`).
fn host_row(host: &Device) -> Value {
    let link = host.interface_type.clone().unwrap_or_default();
    let access_point = host
        .associated_device
        .as_ref()
        .map(reference_tail)
        .unwrap_or_default();
    let link = if access_point.is_empty() {
        link
    } else {
        format!("{link}:{access_point}")
    };
    json!({
        "uid": host.uid,
        "name": host_name(host),
        "ip": host.ip_address,
        "mac": host.phys_address,
        "active": host.active,
        "link": link,
        "src": host.address_source,
        "type": host_type(host),
        "lease_s": host.lease_time_remaining,
    })
}

/// Return the raw hosts read options, which ask for the interface capability
/// that the oracle sends (`cli.py:594-598`).
fn hosts_read_options() -> Value {
    json!({"capability-flags": {"interface": true}})
}

/// Filter the raw host objects the way `hosts [-a]` does (`cli.py:597`).
fn raw_host_rows(hosts: &Value, all: bool) -> Vec<Value> {
    list(Some(hosts))
        .into_iter()
        .filter(|host| all || host.get("Active").is_some_and(is_truthy))
        .cloned()
        .collect()
}

/// Map the raw host objects to the typed model that resolution reads.
///
/// The resolved object stays the raw one, so the reply keeps the wire keys.
fn wire_hosts(hosts: &Value) -> Result<Vec<Device>, CliError> {
    let mut walked = hosts.clone();
    decamelize_action_value(&mut walked);
    serde_json::from_value(walked)
        .map_err(|error| CliError::Api(ApiError::Protocol(format!("cannot read hosts: {error}"))))
}

/// Return the host display name (`cli.py:492-497`).
fn host_name(host: &Device) -> Value {
    let friendly = host.user_friendly_name.as_deref().unwrap_or("");
    if !friendly.is_empty() && !mac_like(friendly) {
        return Value::String(friendly.to_owned());
    }
    let candidates = [
        host.host_name.clone().unwrap_or(Value::Null),
        host.user_host_name
            .as_ref()
            .map_or(Value::Null, |name| Value::String(name.clone())),
        Value::String(friendly.to_owned()),
        host.phys_address
            .as_ref()
            .map_or(Value::Null, |mac| Value::String(mac.clone())),
    ];
    for candidate in candidates {
        if is_truthy(&candidate) {
            return candidate;
        }
    }
    Value::String(String::new())
}

/// Return the host type, preferring the user type (`cli.py:510`).
fn host_type(host: &Device) -> Value {
    let user_type = host.user_device_type.clone().unwrap_or(Value::Null);
    if is_truthy(&user_type) {
        return user_type;
    }
    host.detected_device_type
        .as_ref()
        .map_or(Value::Null, |detected| Value::String(detected.clone()))
}

/// Return whether one string is a MAC address (`cli.py:202`).
fn mac_like(text: &str) -> bool {
    let mut octets = text.split([':', '-']);
    (0..MAC_OCTETS).all(|_| octets.next().is_some_and(is_mac_octet)) && octets.next().is_none()
}

/// Return whether one string is a two-digit hexadecimal octet.
fn is_mac_octet(octet: &str) -> bool {
    octet.len() == MAC_OCTET_DIGITS && octet.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Return the bracketed tail of one reference, mirroring `ref`
/// (`cli.py:148-152`).
fn reference_tail(value: &Value) -> String {
    let Some(text) = value.as_str() else {
        return String::new();
    };
    let Some(text) = text.strip_suffix(']') else {
        return String::new();
    };
    let Some((_, tail)) = text.rsplit_once('[') else {
        return String::new();
    };
    let tail = tail.strip_prefix("Alias=").unwrap_or(tail);
    tail.trim_matches(['\'', '"']).to_owned()
}

/// Project the typed WAN status (`cli.py:892-916`; `DESIGN.md` §5.2).
fn wan_row(wan: &WanStatus) -> Value {
    json!({
        "status": wan.status,
        "ifname": wan.ifname,
        "link_up_s": wan.last_change_secs,
        "ipv4": wan.ipv4.iter().map(|address| json!({
            "IPAddress": address.ip_address,
            "SubnetMask": address.subnet_mask,
            "IPGateway": address.ip_gateway,
            "Dns": address.dns,
            "AddressingType": address.addressing_type,
            "Status": address.status,
        })).collect::<Vec<Value>>(),
        "ipv6": wan.ipv6.iter().map(|address| json!({
            "IPAddress": address.ip_address,
            "Origin": address.origin,
            "IPAddressStatus": address.ip_address_status,
        })).collect::<Vec<Value>>(),
        "ipv6_prefixes": wan.ipv6_prefixes.iter().map(|prefix| json!({
            "Prefix": prefix.prefix,
            "Origin": prefix.origin,
            "PrefixStatus": prefix.prefix_status,
        })).collect::<Vec<Value>>(),
        "stats": {
            "BytesSent": wan.stats.bytes_sent,
            "BytesReceived": wan.stats.bytes_received,
            "ErrorsSent": wan.stats.errors_sent,
            "ErrorsReceived": wan.stats.errors_received,
            "DiscardPacketsSent": wan.stats.discard_packets_sent,
            "DiscardPacketsReceived": wan.stats.discard_packets_received,
        },
    })
}

/// Project the optical module (`cli.py:926-949`).
///
/// A missing or empty module emits an empty object, not an all-null row.
fn fiber_row(optical: Option<&Value>, g988: Option<&Value>) -> Value {
    let Some(optical) = optical.filter(|value| !value.is_null()) else {
        return Value::Object(Map::new());
    };
    let optical_object = optical.as_object();
    if optical_object.is_some_and(Map::is_empty) {
        return Value::Object(Map::new());
    }
    let optical = optical_object;
    let g988 = object(g988);
    let general = object(field(g988, "General"));
    let olt = object(field(general, "OltG"));
    let equipment = object(field(g988, "EquipmentManagement"));
    let onu = object(field(equipment, "OnuG"));
    let images = field(equipment, "SoftwareImages")
        .and_then(Value::as_array)
        .map(|images| {
            images
                .iter()
                .map(software_image_row)
                .collect::<Vec<Value>>()
        })
        .unwrap_or_default();
    json!({
        "status": field_value(optical, "Status"),
        "alarm": field_value(optical, "Alarm"),
        "rx_dbm": milli(field(optical, "OpticalSignalLevel"), 3),
        "tx_dbm": milli(field(optical, "TransmitOpticalLevel"), 3),
        "temp_c": milli(field(optical, "Temperature"), 1),
        "voltage_v": voltage(field(optical, "Voltage")),
        "bias_ma": milli(field(optical, "BIASCurrent"), 2),
        "vendor": field_value(optical, "OpticalVendorName"),
        "part": field_value(optical, "OpticalPartNumber"),
        "last_change_s": field_value(optical, "LastChange"),
        "onu_state": field_value(g988, "GponState"),
        "onu_mode": field_value(g988, "OnuMode"),
        "olt_vendor": hexstr(field_value(olt, "OltVendorId")),
        "onu_serial": field_value(onu, "SerialNumber"),
        "images": images,
    })
}

/// Project one software image row (`cli.py:947-949`).
fn software_image_row(image: &Value) -> Value {
    let image = image.as_object();
    json!({
        "version": hexstr(field_value(image, "Version")),
        "active": field_value(image, "IsActive"),
        "committed": field_value(image, "IsCommitted"),
    })
}

/// Project the LAN configuration (`cli.py:980-997`).
fn lan_row(lan: Option<&Value>, pool: Option<&Value>, dhcp: Option<&Value>) -> Value {
    let addresses = list(lan)
        .into_iter()
        .map(lan_address_row)
        .collect::<Vec<Value>>();
    let pool = object(pool);
    let mut pool_row = Map::with_capacity(POOL_KEYS.len());
    for key in POOL_KEYS {
        pool_row.insert(key.to_owned(), field_value(pool, key));
    }
    json!({
        "ipv4": addresses,
        "dhcp_server": dhcp.cloned().unwrap_or(Value::Null),
        "pool": Value::Object(pool_row),
    })
}

/// Project one LAN IPv4 row (`cli.py:982`).
fn lan_address_row(address: &Value) -> Value {
    let address = address.as_object();
    json!({
        "IPAddress": field_value(address, "IPAddress"),
        "SubnetMask": field_value(address, "SubnetMask"),
        "AddressingType": field_value(address, "AddressingType"),
    })
}

/// Project the DNS settings (`cli.py:1341-1355`).
fn dns_row(dns: &Value) -> Value {
    let client = object(dns.get("Client"));
    let servers = field(client, "Servers")
        .and_then(Value::as_array)
        .map(|servers| servers.iter().map(dns_server_row).collect::<Vec<Value>>())
        .unwrap_or_default();
    let relay_object = dns.get("Relay").and_then(Value::as_object);
    let relay = dns.get("Relay").map_or_else(Map::new, scalars);
    let forwardings = dns_forwardings_rows(relay_object);
    json!({
        "hostnames": field_value(client, "HostName"),
        "local_domains": field_value(client, "LocalDomains"),
        "servers": servers,
        "relay": Value::Object(relay),
        "forwardings": forwardings,
    })
}

/// Project one DNS server row (`cli.py:1345-1347`).
fn dns_server_row(server: &Value) -> Value {
    let server = server.as_object();
    json!({
        "Alias": field_value(server, "Alias"),
        "Enable": field_value(server, "Enable"),
        "Status": field_value(server, "Status"),
        "DNSServer": field_value(server, "DNSServer"),
        "Type": field_value(server, "Type"),
    })
}

/// Project the DNS relay forwardings as `{uid, server, enable}` rows.
fn dns_forwardings_rows(relay: Option<&Map<String, Value>>) -> Vec<Value> {
    let Some(forwardings) = field(relay, "Forwardings") else {
        return Vec::new();
    };
    dns_forwarding_entries(forwardings)
        .into_iter()
        .map(dns_forwarding_row)
        .collect()
}

/// Return the forwarding entry values of one `Forwardings` node.
fn dns_forwarding_entries(forwardings: &Value) -> Vec<&Value> {
    match forwardings {
        Value::Object(object) => match object.get("Forwarding") {
            Some(entry) => list(Some(entry)),
            None if object.is_empty() => Vec::new(),
            None => list(Some(forwardings)),
        },
        other => list(Some(other)),
    }
}

/// Project one forwarding entry, accepting the wire and decamelized keys.
fn dns_forwarding_row(entry: &Value) -> Value {
    let entry = entry.as_object();
    json!({
        "uid": first_field_value(entry, &["uid", "Uid"]),
        "server": first_field_value(entry, &["dns_server", "DNSServer"]),
        "enable": first_field_value(entry, &["enable", "Enable"]),
    })
}

/// Return the first present field among several wire spellings.
fn first_field_value(object: Option<&Map<String, Value>>, keys: &[&str]) -> Value {
    keys.iter()
        .find_map(|key| field(object, key).cloned())
        .unwrap_or(Value::Null)
}

/// Project the voice services (`cli.py:1454-1466`).
fn voice_row(voice: &Value) -> Value {
    let mut lines = Vec::new();
    let mut ports = Vec::new();
    for service in list(Some(voice)) {
        let service = service.as_object();
        for profile in list(field(service, "voice_profiles")) {
            let profile = profile.as_object();
            for line in list(field(profile, "lines")) {
                lines.push(voice_line_row(line));
            }
        }
        for port in list(field(service, "phy_interfaces")) {
            ports.push(voice_port_row(port));
        }
    }
    json!({"lines": lines, "ports": ports})
}

/// Project one voice line, keeping only the present keys (`cli.py:1458`).
fn voice_line_row(line: &Value) -> Value {
    let mut row = Map::with_capacity(VOICE_LINE_FIELDS.len());
    for (output, source) in VOICE_LINE_FIELDS {
        if let Some(value) = line.get(source) {
            row.insert(output.to_owned(), value.clone());
        }
    }
    Value::Object(row)
}

/// Project one phone port (`cli.py:1462-1464`).
fn voice_port_row(port: &Value) -> Value {
    let port = port.as_object();
    json!({
        "Alias": field_value(port, "alias"),
        "PhyInterfaceType": field_value(port, "phy_interface_type"),
        "Status": field_value(port, "status"),
        "Description": field_value(port, "description"),
    })
}

/// Project the LED read (`cli.py:1480-1489`).
fn leds_row(power_saving: Option<&Value>, mode: Option<&Value>) -> Value {
    json!({
        "power_saving": power_saving.cloned().unwrap_or(Value::Null),
        "mode": mode.cloned().unwrap_or(Value::Null),
    })
}

/// Divide one millimetre-integer by 1000 and round it (`cli.py:566-567`).
fn milli(value: Option<&Value>, digits: i32) -> Value {
    let Some(value) = value.and_then(Value::as_f64) else {
        return Value::Null;
    };
    rounded(value / 1000.0, digits)
}

/// Divide one micro-unit by `1e6` and round it (`cli.py:933`).
#[expect(
    clippy::cast_precision_loss,
    reason = "a real voltage in micro-volts is far inside f64's exact integer range"
)]
fn voltage(value: Option<&Value>) -> Value {
    let Some(value) = value.and_then(Value::as_i64) else {
        return Value::Null;
    };
    rounded(value as f64 / 1_000_000.0, 3)
}

/// Round one float to the given decimal places the way Python's `round`
/// does.
fn rounded(value: f64, digits: i32) -> Value {
    let factor = 10_f64.powi(digits);
    let rounded = (value * factor).round_ties_even() / factor;
    serde_json::Number::from_f64(rounded).map_or(Value::Null, Value::Number)
}

/// Decode one hex-encoded ASCII string, or return the value unchanged
/// (`cli.py:951-957`).
fn hexstr(value: Value) -> Value {
    let decoded = value
        .as_str()
        .filter(|text| !text.is_empty())
        .and_then(decode_hex_ascii);
    match decoded {
        Some(text) => Value::String(text),
        None => value,
    }
}

/// Decode one even-length hexadecimal string into ASCII text.
fn decode_hex_ascii(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let mut decoded = Vec::with_capacity(bytes.len() / 2);
    let mut index = 0;
    while index < bytes.len() {
        let high = hex_digit(*bytes.get(index)?)?;
        let low = hex_digit(*bytes.get(index + 1)?)?;
        decoded.push((high << 4) | low);
        index += 2;
    }
    let text = String::from_utf8(decoded).ok()?;
    text.is_ascii().then(|| text.trim().to_owned())
}

/// Return the value of one hexadecimal digit.
fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

// ---------------------------------------------------------------- host group

/// Run `host show IDENT` (`cli.py:622-625`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error, or
/// [`CliError::NotFound`] when no host matches the identifier.
pub(crate) async fn run_host_show(
    context: &RunContext<'_>,
    ident: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let raw = session.read_hosts_wire().await?;
    let hosts = wire_hosts(&raw)?;
    let host = resolve_host(ident, &hosts)?;
    let index = hosts
        .iter()
        .position(|candidate| std::ptr::eq(candidate, host));
    let row = index
        .and_then(|index| list(Some(&raw)).get(index).copied())
        .cloned()
        .unwrap_or(Value::Null);
    session.render(context, &row)
}

/// Resolve one host identifier in the oracle's order: uid, MAC, IP, display
/// name, then host name, preferring an active host (`cli.py:601-614`).
///
/// # Errors
///
/// Return [`CliError::NotFound`] when no host matches.
pub(crate) fn resolve_host<'a>(ident: &str, hosts: &'a [Device]) -> Result<&'a Device, CliError> {
    let wanted = ident.trim();
    let predicates: [fn(&Device, &str) -> bool; 5] = [
        matches_uid,
        matches_mac,
        matches_ip,
        matches_display_name,
        matches_host_name,
    ];
    for predicate in predicates {
        if let Some(host) = first_matching(hosts, |host| predicate(host, wanted)) {
            return Ok(host);
        }
    }
    Err(CliError::NotFound {
        what: "host".to_owned(),
        ident: ident.to_owned(),
    })
}

/// Return whether one host's uid equals the identifier (`cli.py:602`).
fn matches_uid(host: &Device, wanted: &str) -> bool {
    !wanted.is_empty()
        && wanted.chars().all(|character| character.is_ascii_digit())
        && host.uid.is_some_and(|uid| uid.to_string() == wanted)
}

/// Return whether one host's normalized MAC equals the identifier
/// (`cli.py:603`).
fn matches_mac(host: &Device, wanted: &str) -> bool {
    mac_norm(host.phys_address.as_deref().unwrap_or("")) == mac_norm(wanted)
}

/// Return whether one host's IP equals the identifier (`cli.py:604`).
fn matches_ip(host: &Device, wanted: &str) -> bool {
    host.ip_address.as_deref() == Some(wanted)
}

/// Return whether one host's display name equals the identifier
/// (`cli.py:605`).
fn matches_display_name(host: &Device, wanted: &str) -> bool {
    python_str(Some(&host_name(host))).to_lowercase() == wanted.to_lowercase()
}

/// Return whether one host's `HostName` equals the identifier
/// (`cli.py:606`).
fn matches_host_name(host: &Device, wanted: &str) -> bool {
    host.host_name
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase()
        == wanted.to_lowercase()
}

/// Return the first active match, or the first match (`cli.py:611-613`).
fn first_matching(hosts: &[Device], predicate: impl Fn(&Device) -> bool) -> Option<&Device> {
    let mut fallback = None;
    for host in hosts {
        if !predicate(host) {
            continue;
        }
        if host.active == Some(true) {
            return Some(host);
        }
        fallback.get_or_insert(host);
    }
    fallback
}

/// Normalize one MAC address the way the oracle does (`cli.py:201-202`).
fn mac_norm(mac: &str) -> String {
    mac.trim().to_lowercase().replace('-', ":")
}

// ---------------------------------------------------------------- wifi group

/// Run `wifi list` (`cli.py:714-717`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_wifi_list(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let rows = Value::Array(wifi_rows(&wifi_read(&mut session).await?));
    session.render(context, &rows)
}

/// Run `wifi show IDENT` (`cli.py:721-724`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error, or
/// [`CliError::NotFound`] when no network matches the identifier.
pub(crate) async fn run_wifi_show(
    context: &RunContext<'_>,
    ident: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let rows = wifi_rows(&wifi_read(&mut session).await?);
    let row = resolve_wifi(ident, &rows)?;
    session.render(context, &row)
}

/// Read the three Wi-Fi tables that the join needs (`cli.py:689-695`).
///
/// # Errors
///
/// Return the mapped API error; a session error also clears the cache.
async fn wifi_read(session: &mut Session) -> Result<Vec<(String, Option<Value>)>, CliError> {
    session
        .read_many(
            &[
                ("ssids".to_owned(), WIFI_SSIDS_XPATH.to_owned()),
                ("aps".to_owned(), WIFI_APS_XPATH.to_owned()),
                ("radios".to_owned(), WIFI_RADIOS_XPATH.to_owned()),
            ],
            true,
        )
        .await
}

/// Run `wifi radios` (`cli.py:765-786`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_wifi_radios(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let radios = session.read_wire_one(WIFI_RADIOS_XPATH).await?;
    let rows = Value::Array(wifi_radio_rows(&radios));
    session.render(context, &rows)
}

/// Run `wifi steering show`.
///
/// `status` is runtime state and can lag `enable` until the Wi-Fi stack
/// reloads. The command never reboots the modem to force the status.
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_wifi_steering_show(
    context: &RunContext<'_>,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let steering = session.read_wire_one(BAND_STEERING_XPATH).await?;
    let row = band_steering_row(&steering);
    session.render(context, &row)
}

/// Resolve one Wi-Fi identifier to its access-point alias.
///
/// # Errors
///
/// Return the read, not-found or protocol error.
async fn resolve_ap_alias(session: &mut Session, ident: &str) -> Result<String, CliError> {
    let rows = wifi_rows(&wifi_read(session).await?);
    let row = resolve_wifi(ident, &rows)?;
    Ok(wifi_identity(&row, "ap", "access-point alias")?.to_owned())
}

/// Run `wifi mac-filter show AP`.
///
/// # Errors
///
/// Return the client-build, login, read, resolve, not-found or pipeline error.
pub(crate) async fn run_wifi_mac_filter_show(
    context: &RunContext<'_>,
    ident: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let ap = resolve_ap_alias(&mut session, ident).await?;
    let wire = session.read_wire_one(&ap_xpath(&ap)).await?;
    let row = mac_filter_row(&wire);
    session.render(context, &row)
}

/// Run `wifi radio-advanced RADIO`.
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_wifi_radio_advanced(
    context: &RunContext<'_>,
    radio: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let wire = session.read_wire_one(&radio_xpath(radio)).await?;
    let row = radio_advanced_row(&wire);
    session.render(context, &row)
}

/// Run `wifi clients [-a]` (`cli.py:816-849`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_wifi_clients(
    context: &RunContext<'_>,
    all: bool,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let values = session
        .read_many(
            &[
                ("aps".to_owned(), WIFI_APS_XPATH.to_owned()),
                ("hosts".to_owned(), HOSTS_XPATH.to_owned()),
                ("ssids".to_owned(), WIFI_SSIDS_XPATH.to_owned()),
            ],
            true,
        )
        .await?;
    let rows = Value::Array(wifi_client_rows(&values, all));
    session.render(context, &rows)
}

/// Run `wifi neighbors` (`cli.py:866-868`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_wifi_neighbors(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let payload = session.read_wire_one(WIFI_NEIGHBORS_XPATH).await?;
    session.render(context, &payload)
}

/// Project the Wi-Fi join rows (`cli.py:666-699`).
fn wifi_rows(values: &[(String, Option<Value>)]) -> Vec<Value> {
    let radios: BTreeMap<String, &Value> = list(value(values, "radios"))
        .into_iter()
        .map(|radio| (python_str(field(radio.as_object(), "Alias")), radio))
        .collect();
    let aps: BTreeMap<String, &Value> = list(value(values, "aps"))
        .into_iter()
        .map(|ap| {
            (
                reference_tail(field(ap.as_object(), "SSIDReference").unwrap_or(&Value::Null)),
                ap,
            )
        })
        .collect();
    list(value(values, "ssids"))
        .into_iter()
        .map(|ssid| wifi_join_row(ssid, &aps, &radios))
        .collect()
}

/// Project one Wi-Fi network row (`cli.py:676-698`).
fn wifi_join_row<'a>(
    ssid: &'a Value,
    aps: &BTreeMap<String, &'a Value>,
    radios: &BTreeMap<String, &'a Value>,
) -> Value {
    let ssid_object = ssid.as_object();
    let ap = aps
        .get(&python_str(field(ssid_object, "Alias")))
        .copied()
        .and_then(Value::as_object);
    let radio = radios
        .get(&reference_tail(
            field(ssid_object, "LowerLayers").unwrap_or(&Value::Null),
        ))
        .copied()
        .and_then(Value::as_object);
    let security = field(ap, "Security").and_then(Value::as_object);
    let hidden = match field(ap, "SSIDAdvertisementEnabled") {
        None => false,
        Some(value) => !is_truthy(value),
    };
    let clients = ap.map_or(0, |ap| {
        list(field(Some(ap), "AssociatedDevices"))
            .into_iter()
            .filter(|device| {
                device
                    .as_object()
                    .and_then(|device| device.get("Active"))
                    .is_some_and(is_truthy)
            })
            .count()
    });
    let mut row = Map::new();
    row.insert("alias".to_owned(), field_value(ssid_object, "Alias"));
    row.insert("ap".to_owned(), field_value(ap, "Alias"));
    insert_radio_identity(&mut row, radio);
    row.insert("ssid".to_owned(), field_value(ssid_object, "SSID"));
    row.insert("enabled".to_owned(), field_value(ssid_object, "Enable"));
    row.insert("status".to_owned(), field_value(ssid_object, "Status"));
    row.insert("hidden".to_owned(), Value::Bool(hidden));
    row.insert("security".to_owned(), field_value(security, "ModeEnabled"));
    row.insert(
        "password".to_owned(),
        field_value(security, "KeyPassphrase"),
    );
    insert_radio_channel(&mut row, radio);
    row.insert("clients".to_owned(), Value::from(clients));
    row.insert("bssid".to_owned(), field_value(ssid_object, "BSSID"));
    Value::Object(row)
}

/// Insert the alias and band of the SSID's radio, when one is present.
fn insert_radio_identity(row: &mut Map<String, Value>, radio: Option<&Map<String, Value>>) {
    let Some(radio) = radio else {
        return;
    };
    row.insert("radio".to_owned(), field_value(Some(radio), "Alias"));
    row.insert(
        "band".to_owned(),
        field_value(Some(radio), "OperatingFrequencyBand"),
    );
}

/// Insert the channel and bandwidth of the SSID's radio, when one is present.
fn insert_radio_channel(row: &mut Map<String, Value>, radio: Option<&Map<String, Value>>) {
    let Some(radio) = radio else {
        return;
    };
    row.insert("channel".to_owned(), field_value(Some(radio), "Channel"));
    row.insert(
        "bandwidth".to_owned(),
        field_value(Some(radio), "OperatingChannelBandwidth"),
    );
}

/// Resolve one Wi-Fi network by alias, access-point alias or SSID name
/// (`cli.py:701-706`).
///
/// # Errors
///
/// Return [`CliError::NotFound`] when no row matches.
fn resolve_wifi(ident: &str, rows: &[Value]) -> Result<Value, CliError> {
    let wanted = ident.to_lowercase();
    let keys = ["alias", "ap", "ssid"];
    for row in rows {
        for key in keys {
            if python_str(row.get(key)).to_lowercase() == wanted {
                return Ok(row.clone());
            }
        }
    }
    Err(CliError::NotFound {
        what: "wifi network".to_owned(),
        ident: ident.to_owned(),
    })
}

/// Return one resolved Wi-Fi identity field, or a typed protocol error.
///
/// # Errors
///
/// Return [`ApiError::Protocol`] when the projection has no alias, so a write
/// never targets an empty predicate such as `SSID[Alias=""]`.
fn wifi_identity<'a>(row: &'a Value, key: &str, what: &str) -> Result<&'a str, CliError> {
    row.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| CliError::Api(ApiError::Protocol(format!("wifi network has no {what}"))))
}

/// Project the radio rows, keeping only the present keys (`cli.py:769-785`).
fn wifi_radio_rows(radios: &Value) -> Vec<Value> {
    list(Some(radios))
        .into_iter()
        .map(|radio| {
            let radio = radio.as_object();
            let mut row = Map::with_capacity(RADIO_KEYS.len());
            for key in RADIO_KEYS {
                if let Some(value) = field(radio, key) {
                    row.insert(key.to_owned(), value.clone());
                }
            }
            Value::Object(row)
        })
        .collect()
}

/// Project the Wi-Fi client rows (`cli.py:824-848`).
fn wifi_client_rows(values: &[(String, Option<Value>)], all: bool) -> Vec<Value> {
    let hosts = list(value(values, "hosts"));
    let names = host_names(&hosts);
    let ips = host_ips(&hosts);
    let ssids = ssid_names(values);
    let mut rows = Vec::new();
    for ap in list(value(values, "aps")) {
        let ap_object = ap.as_object();
        let ap_alias = field_value(ap_object, "Alias");
        let ssid = ssid_for(ap_object, &ssids);
        for device in list(field(ap_object, "AssociatedDevices")) {
            let device_object = device.as_object();
            if !(all || field(device_object, "Active").is_some_and(is_truthy)) {
                continue;
            }
            let mac = mac_norm(
                field(device_object, "MACAddress")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            );
            let ip = match field(device_object, "IPAddress") {
                Some(value) if is_truthy(value) => value.clone(),
                _ => ips.get(&mac).cloned().unwrap_or(Value::Null),
            };
            let name = names
                .get(&mac)
                .cloned()
                .unwrap_or_else(|| Value::String(String::new()));
            rows.push(json!({
                "name": name,
                "mac": mac,
                "ip": ip,
                "ap": ap_alias.clone(),
                "ssid": ssid.clone(),
                "signal_dbm": field_value(device_object, "SignalStrength"),
                "down_kbps": field_value(device_object, "LastDataDownlinkRate"),
                "up_kbps": field_value(device_object, "LastDataUplinkRate"),
                "std": field_value(device_object, "OperatingStandard"),
                "active": field_value(device_object, "Active"),
            }));
        }
    }
    rows
}

/// Map each wire host's normalized MAC to its display name.
fn host_names(hosts: &[&Value]) -> BTreeMap<String, Value> {
    hosts
        .iter()
        .map(|host| (host_mac(host), wire_host_name(host)))
        .collect()
}

/// Map each wire host's normalized MAC to its IP address.
fn host_ips(hosts: &[&Value]) -> BTreeMap<String, Value> {
    hosts
        .iter()
        .map(|host| {
            (
                host_mac(host),
                host.get("IPAddress").cloned().unwrap_or(Value::Null),
            )
        })
        .collect()
}

/// Map each SSID alias to its SSID name.
fn ssid_names(values: &[(String, Option<Value>)]) -> BTreeMap<String, Value> {
    list(value(values, "ssids"))
        .into_iter()
        .map(|ssid| {
            (
                python_str(field(ssid.as_object(), "Alias")),
                field_value(ssid.as_object(), "SSID"),
            )
        })
        .collect()
}

/// Return the SSID name of one access point.
fn ssid_for(access_point: Option<&Map<String, Value>>, ssids: &BTreeMap<String, Value>) -> Value {
    ssids
        .get(&reference_tail(
            field(access_point, "SSIDReference").unwrap_or(&Value::Null),
        ))
        .cloned()
        .unwrap_or(Value::Null)
}

/// Return the normalized MAC of one wire host.
fn host_mac(host: &Value) -> String {
    mac_norm(
        host.get("PhysAddress")
            .and_then(Value::as_str)
            .unwrap_or(""),
    )
}

/// Return the display name of one wire host (`cli.py:492-497`).
fn wire_host_name(host: &Value) -> Value {
    let object = host.as_object();
    let friendly = field(object, "UserFriendlyName")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !friendly.is_empty() && !mac_like(friendly) {
        return Value::String(friendly.to_owned());
    }
    for key in ["HostName", "UserHostName"] {
        let candidate = field_value(object, key);
        if is_truthy(&candidate) {
            return candidate;
        }
    }
    if !friendly.is_empty() {
        return Value::String(friendly.to_owned());
    }
    Value::String(
        field(object, "PhysAddress")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    )
}

// ---------------------------------------------------------------- dhcp group

/// Run `dhcp leases [-a]` (`cli.py:1004-1028`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_dhcp_leases(
    context: &RunContext<'_>,
    all: bool,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let values = session
        .read_many(
            &[
                ("clients".to_owned(), format!("{POOL_XPATH}/Clients")),
                ("hosts".to_owned(), HOSTS_XPATH.to_owned()),
            ],
            true,
        )
        .await?;
    let rows = Value::Array(dhcp_lease_rows(&values, all));
    session.render(context, &rows)
}

/// Run `dhcp reservations` (`cli.py:1034-1043`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_dhcp_reservations(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let addresses = session
        .read_wire_one(&format!("{POOL_XPATH}/StaticAddresses"))
        .await?;
    let rows = Value::Array(dhcp_reservation_rows(&addresses));
    session.render(context, &rows)
}

/// Project the lease rows, joining each client with its host
/// (`cli.py:1009-1027`).
fn dhcp_lease_rows(values: &[(String, Option<Value>)], all: bool) -> Vec<Value> {
    let hosts: BTreeMap<String, &Value> = list(value(values, "hosts"))
        .into_iter()
        .map(|host| (host_mac(host), host))
        .collect();
    let mut rows = Vec::new();
    for client in list(value(values, "clients")) {
        let client_object = client.as_object();
        let active = field_value(client_object, "Active");
        if !(all || is_truthy(&active)) {
            continue;
        }
        let address = field(client_object, "IPv4Addresses")
            .and_then(Value::as_array)
            .and_then(|addresses| addresses.first())
            .unwrap_or(&Value::Null);
        let mac = mac_norm(
            field(client_object, "Chaddr")
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        let host = hosts.get(&mac).copied();
        let name = host.map_or_else(|| Value::String(String::new()), wire_host_name);
        rows.push(json!({
            "name": name,
            "ip": field_value(address.as_object(), "IPAddress"),
            "mac": mac,
            "lease_s": host
                .and_then(|host| host.get("LeaseTimeRemaining"))
                .cloned()
                .unwrap_or(Value::Null),
            "active": active,
        }));
    }
    rows
}

/// Project the static reservation rows (`cli.py:1037-1042`).
fn dhcp_reservation_rows(addresses: &Value) -> Vec<Value> {
    list(Some(addresses))
        .into_iter()
        .map(|address| {
            let address = address.as_object();
            json!({
                "alias": field_value(address, "Alias"),
                "mac": field_value(address, "Chaddr"),
                "ip": field_value(address, "Yiaddr"),
                "enabled": field_value(address, "Enable"),
            })
        })
        .collect()
}

// ---------------------------------------------------------------- port forwarding

/// Run `portfw list [-a]` (`cli.py:1148-1158`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_portfw_list(
    context: &RunContext<'_>,
    all: bool,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let mappings = session.read_wire_one(PORT_MAPPINGS_XPATH).await?;
    let rows = Value::Array(portfw_rows(&mappings, all));
    session.render(context, &rows)
}

/// Project one port-mapping row (`cli.py:1123-1140`).
fn pm_row(mapping: &Value) -> Value {
    let mapping = mapping.as_object();
    let start = field(mapping, "ExternalPort");
    let end = field(mapping, "ExternalPortEndRange");
    let mut ext_port = python_str(start);
    if truthy(end) && !python_equal(end, start) {
        ext_port.push('-');
        ext_port.push_str(&python_str(end));
    }
    json!({
        "uid": field_value(mapping, "uid"),
        "alias": field_value(mapping, "Alias"),
        "desc": field_value(mapping, "Description"),
        "enabled": field_value(mapping, "Enable"),
        "status": field_value(mapping, "Status"),
        "proto": field_value(mapping, "Protocol"),
        "ext_port": ext_port,
        "int_port": field_value(mapping, "InternalPort"),
        "ip": field_value(mapping, "InternalClient"),
        "remote": or_null(field_value(mapping, "RemoteHost")),
        "service": field_value(mapping, "Service"),
        "creator": field_value(mapping, "Creator"),
    })
}

/// Project the port-forwarding rows and apply the oracle's default filter
/// (`cli.py:1152-1157`).
fn portfw_rows(mappings: &Value, all: bool) -> Vec<Value> {
    list(Some(mappings))
        .into_iter()
        .filter(|mapping| all || is_portfw_rule(mapping))
        .map(pm_row)
        .collect()
}

/// Return whether one mapping is a user rule rather than DMZ, `UPnP` or a
/// hidden mapping (`cli.py:1155-1157`).
fn is_portfw_rule(mapping: &Value) -> bool {
    let object = mapping.as_object();
    field(object, "Service").and_then(Value::as_str) != Some("DMZ")
        && !matches!(
            field(object, "Creator").and_then(Value::as_str),
            Some("UPNP" | "HIDDEN")
        )
}

// ---------------------------------------------------------------- dmz / firewall / ddns / upnp

/// Run `dmz show` (`cli.py:1242-1252`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_dmz_show(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let dmz = session.read_wire_one(DMZ_XPATH).await?;
    let row = dmz_row(&dmz);
    session.render(context, &row)
}

/// Project the DMZ state (`cli.py:1246-1251`).
fn dmz_row(dmz: &Value) -> Value {
    let dmz = dmz.as_object();
    json!({
        "enabled": field_value(dmz, "Enable"),
        "status": field_value(dmz, "Status"),
        "ip": or_null(field_value(dmz, "InternalClient")),
        "mac": or_null(field_value(dmz, "InternalMACAddress")),
    })
}

/// Run `firewall show` (`cli.py:1283-1305`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_firewall_show(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let firewall = session.read_wire_one(FIREWALL_XPATH).await?;
    let row = firewall_row(&firewall);
    session.render(context, &row)
}

/// Project the firewall state (`cli.py:1288-1304`).
fn firewall_row(firewall: &Value) -> Value {
    let firewall = firewall.as_object();
    let mut row = Map::with_capacity(FIREWALL_KEYS.len() + 2);
    for key in FIREWALL_KEYS {
        row.insert(key.to_owned(), field_value(firewall, key));
    }
    let levels = list(field(firewall, "Levels"))
        .into_iter()
        .map(|level| field_value(level.as_object(), "Name"))
        .collect::<Vec<Value>>();
    let interfaces = list(field(firewall, "Interfaces"))
        .into_iter()
        .map(|interface| {
            let interface = interface.as_object();
            json!({
                "uid": field_value(interface, "uid"),
                "iface": reference_tail(
                    field(interface, "Interface").unwrap_or(&Value::Null)
                ),
                "RespondToPing4": field_value(interface, "RespondToPing4"),
                "RespondToPing6": field_value(interface, "RespondToPing6"),
                "EnableIpSourceCheck": field_value(interface, "EnableIpSourceCheck"),
            })
        })
        .collect::<Vec<Value>>();
    row.insert("levels".to_owned(), Value::Array(levels));
    row.insert("interfaces".to_owned(), Value::Array(interfaces));
    Value::Object(row)
}

/// Run `ddns show` (`cli.py:1360-1371`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_ddns_show(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let ddns = session.read_wire_one(DDNS_XPATH).await?;
    let row = ddns_row(&ddns);
    session.render(context, &row)
}

/// Project the dynamic DNS clients and providers (`cli.py:1365-1371`).
fn ddns_row(ddns: &Value) -> Value {
    let ddns = ddns.as_object();
    let clients = list(field(ddns, "Clients"))
        .into_iter()
        .map(|client| {
            let mut row = scalars(client);
            let hostnames = list(field(client.as_object(), "Hostnames"))
                .into_iter()
                .map(|hostname| field_value(hostname.as_object(), "Name"))
                .collect::<Vec<Value>>();
            row.insert("hostnames".to_owned(), Value::Array(hostnames));
            Value::Object(row)
        })
        .collect::<Vec<Value>>();
    let services = list(field(ddns, "Services"))
        .into_iter()
        .map(|service| field_value(service.as_object(), "Name"))
        .collect::<Vec<Value>>();
    json!({"clients": clients, "services": services})
}

/// Run `upnp show` (`cli.py:1410-1422`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_upnp_show(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let values = session
        .read_many(
            &[
                ("dev".to_owned(), UPNP_DEVICE_XPATH.to_owned()),
                ("maps".to_owned(), PORT_MAPPINGS_XPATH.to_owned()),
            ],
            true,
        )
        .await?;
    let row = upnp_row(&values);
    session.render(context, &row)
}

/// Project the `UPnP` state and its mappings (`cli.py:1414-1421`).
fn upnp_row(values: &[(String, Option<Value>)]) -> Value {
    let device = object(value(values, "dev"));
    let mappings = list(value(values, "maps"))
        .into_iter()
        .filter(|mapping| {
            field(mapping.as_object(), "Creator").and_then(Value::as_str) == Some("UPNP")
        })
        .map(pm_row)
        .collect::<Vec<Value>>();
    json!({
        "enabled": field_value(device, "Enable"),
        "igd": field_value(device, "UPnPIGD"),
        "mappings": mappings,
    })
}

// ---------------------------------------------------------------- diagnostics / system

/// Run `diag arp` (`cli.py:1584-1592`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_diag_arp(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let tables = session.read_wire_one(ARP_XPATH).await?;
    let rows = Value::Array(arp_rows(&tables));
    session.render(context, &rows)
}

/// Project the scalar ARP table rows (`cli.py:1587-1591`).
fn arp_rows(tables: &Value) -> Vec<Value> {
    list(Some(tables))
        .into_iter()
        .map(|table| Value::Object(scalars(table)))
        .collect()
}

/// Run `diag speedtest-results` (`cli.py:1604-1608`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_diag_speedtest_results(
    context: &RunContext<'_>,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let speed_test = session.read_wire_one(SPEED_TEST_XPATH).await?;
    session.render(context, &speed_test)
}

/// Run `system logs [--save PATH] [--tail N]` (`cli.py:1667-1691`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error, or a usage error
/// when the `--save` file cannot be written.
pub(crate) async fn run_system_logs(
    context: &RunContext<'_>,
    save: Option<&Path>,
    tail: Option<i64>,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let text = session.logs().await?;
    let text = apply_tail(&text, tail);
    let Some(path) = save else {
        return Ok(session.render_text(text.into_owned()));
    };
    let written = redact_log_text(&text);
    let bytes = written.chars().count();
    let target = path.to_path_buf();
    tokio::task::spawn_blocking(move || write_private_file(&target, &written))
        .await
        .map_err(|error| CliError::Usage(format!("cannot write {}: {error}", path.display())))??;
    let row = json!({
        "ok": true,
        "path": path.to_string_lossy(),
        "bytes": bytes,
    });
    session.render(context, &row)
}

/// Keep the last `tail` lines, mirroring `text.splitlines()[-tail:]`
/// (`cli.py:1682-1683`).
///
/// Without a tail the input is borrowed, so the common path copies nothing.
fn apply_tail(text: &str, tail: Option<i64>) -> Cow<'_, str> {
    let Some(tail) = tail.filter(|tail| *tail != 0) else {
        return Cow::Borrowed(text);
    };
    let lines = text.lines().collect::<Vec<&str>>();
    let start = if tail > 0 {
        lines
            .len()
            .saturating_sub(usize::try_from(tail).unwrap_or(usize::MAX))
    } else {
        usize::try_from(tail.saturating_neg())
            .unwrap_or(usize::MAX)
            .min(lines.len())
    };
    Cow::Owned(lines.get(start..).unwrap_or_default().join("\n"))
}

/// Apply the pipeline's key-suffix redaction to raw log text
/// (`DESIGN.md` §12.2).
fn redact_log_text(text: &str) -> String {
    let mut redacted = String::with_capacity(text.len());
    for chunk in text.split_inclusive('\n') {
        match chunk.strip_suffix('\n') {
            Some(line) => {
                redacted.push_str(&redact_log_line(line));
                redacted.push('\n');
            }
            None => redacted.push_str(&redact_log_line(chunk)),
        }
    }
    redacted
}

/// Redact every `key=value` token on one log line.
///
/// The scan walks the whole line, so a second secret after an ordinary
/// `key=value` pair is still redacted, and spaces around the `=` are kept.
fn redact_log_line(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut redacted = String::with_capacity(line.len());
    let mut index = 0;
    while index < bytes.len() {
        let key_start = index;
        let mut cursor = index;
        while bytes.get(cursor).is_some_and(|byte| is_log_key_byte(*byte)) {
            cursor += 1;
        }
        let key = line.get(key_start..cursor).unwrap_or_default();
        let mut equals = cursor;
        while bytes.get(equals) == Some(&b' ') {
            equals += 1;
        }
        if !key.is_empty() && bytes.get(equals) == Some(&b'=') {
            let mut value_start = equals + 1;
            while bytes.get(value_start) == Some(&b' ') {
                value_start += 1;
            }
            let mut value_end = value_start;
            while bytes
                .get(value_end)
                .is_some_and(|byte| !byte.is_ascii_whitespace())
            {
                value_end += 1;
            }
            redacted.push_str(line.get(key_start..value_start).unwrap_or_default());
            let value = line.get(value_start..value_end).unwrap_or_default();
            if output::is_secret_key(key) && !output::is_write_only(value) {
                redacted.push_str("***");
            } else {
                redacted.push_str(value);
            }
            index = value_end;
            continue;
        }
        let character = line.get(index..).and_then(|rest| rest.chars().next());
        let Some(character) = character else {
            break;
        };
        redacted.push(character);
        index += character.len_utf8();
    }
    redacted
}

/// Return whether one byte may appear in a log line key.
fn is_log_key_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
}

/// Write one file with mode 0600, created private and never widened
/// (`DESIGN.md` §12.2).
///
/// A pre-existing file keeps its inode, so the mode is set again after the
/// open; the create mode alone would leave a 0644 file readable.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the file cannot be created or written.
fn write_private_file(path: &Path, text: &str) -> Result<(), CliError> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    let mut file = options
        .open(path)
        .map_err(|error| CliError::Usage(format!("cannot write {}: {error}", path.display())))?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))
        .map_err(|error| CliError::Usage(format!("cannot write {}: {error}", path.display())))?;
    file.write_all(text.as_bytes())
        .map_err(|error| CliError::Usage(format!("cannot write {}: {error}", path.display())))
}

/// Run `system accounts` (`cli.py:1692-1710`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_system_accounts(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let accounts = session.read_wire_one(ACCOUNTS_XPATH).await?;
    let rows = Value::Array(accounts_rows(&accounts));
    session.render(context, &rows)
}

/// Run `system reboot [--dry-run] [--yes]` (`cli.py:1619-1625`).
///
/// A live reboot is operator-only. This handler only builds and gates the
/// action; the fake-modem tests are the only automated proof.
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_system_reboot(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    Session::write(
        context,
        vec![reboot_action()],
        WriteGate::confirm_always(context, "reboot"),
    )
    .await
}

/// Build the reboot action with the oracle's `source=GUI` (`cli.py:1625`).
fn reboot_action() -> Action {
    Action::rpc(Some("Device"), "reboot", Some(json!({"source": "GUI"})))
}

/// Run `system factory-reset [--mode] [--dry-run] [--yes]`
/// (`cli.py:1628-1640`).
///
/// A live factory reset is operator-only. This handler only builds and gates
/// the action; the fake-modem tests are the only automated proof.
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_system_factory_reset(
    context: &RunContext<'_>,
    mode: Option<&str>,
) -> Result<RunOutput, CliError> {
    Session::write(
        context,
        vec![factory_reset_action(mode)],
        WriteGate::confirm_always(context, "factory reset"),
    )
    .await
}

/// Build the `reinitialize` action of `system factory-reset`
/// (`cli.py:1635-1640`).
fn factory_reset_action(mode: Option<&str>) -> Action {
    let parameters = mode
        .filter(|mode| !mode.is_empty())
        .map_or_else(|| json!({}), |mode| json!({"RestoreMode": mode}));
    Action::rpc(Some("Device"), "reinitialize", Some(parameters))
}

/// Run `system password --new ... [--old ...] [--dry-run] [--yes]`
/// (`cli.py:1643-1664`).
///
/// When `--old` is absent the current password comes from `modem.password` in
/// the loaded configuration.
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_system_password(
    context: &RunContext<'_>,
    old: Option<&str>,
    new: &str,
) -> Result<RunOutput, CliError> {
    let configured = context.resolved.config.modem.password.expose();
    let old = old.or((!configured.is_empty()).then_some(configured));
    Session::write(
        context,
        vec![password_action(
            &context.resolved.config.modem.user,
            old,
            new,
        )],
        WriteGate::confirm_always(context, "password change"),
    )
    .await
}

/// Build the `changeClearPassword` action (`cli.py:1653-1662`).
fn password_action(user: &str, old: Option<&str>, new: &str) -> Action {
    let xpath = format!(
        "Device/UserAccounts/Users/User[Login={}]",
        quote_predicate(user)
    );
    let old = old.map_or(Value::Null, |value| Value::String(value.to_owned()));
    Action::rpc(
        Some(&xpath),
        "changeClearPassword",
        Some(json!({"OldPassword": old, "NewPassword": new})),
    )
}

/// Project the account profiles and their permission lists
/// (`cli.py:1696-1710`).
fn accounts_rows(accounts: &Value) -> Vec<Value> {
    let accounts = accounts.as_object();
    list(field(accounts, "Profiles"))
        .into_iter()
        .map(account_row)
        .collect()
}

/// Project one account profile (`cli.py:1699-1709`).
fn account_row(profile: &Value) -> Value {
    let profile = profile.as_object();
    let mut write = Vec::new();
    let mut read_only = Vec::new();
    for functionality in list(field(profile, "Functionalities")) {
        let functionality = functionality.as_object();
        let Some(name) = field(functionality, "Name").and_then(Value::as_str) else {
            continue;
        };
        let write_enabled =
            field(functionality, "WriteAccess").and_then(Value::as_str) == Some("ENABLED");
        let read_enabled =
            field(functionality, "ReadAccess").and_then(Value::as_str) == Some("ENABLED");
        if write_enabled {
            write.push(name.to_owned());
        } else if read_enabled {
            read_only.push(name.to_owned());
        }
    }
    write.sort_unstable();
    read_only.sort_unstable();
    json!({
        "name": field_value(profile, "Name"),
        "write": write,
        "read_only": read_only,
    })
}

// ---------------------------------------------------------------- scalar helpers

/// Render one JSON value the way Python's `str` does for the leaves that the
/// oracle stringifies (`cli.py:1125-1128`).
fn python_str(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "None".to_owned(),
        Some(Value::Bool(true)) => "True".to_owned(),
        Some(Value::Bool(false)) => "False".to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(other) => other.to_string(),
    }
}

/// Compare two optional values the way Python's `==` does for numbers
/// (`cli.py:1126`).
fn python_equal(left: Option<&Value>, right: Option<&Value>) -> bool {
    let left = left.filter(|value| !value.is_null());
    let right = right.filter(|value| !value.is_null());
    match (left, right) {
        (Some(Value::Number(a)), Some(Value::Number(b))) => a.as_f64() == b.as_f64(),
        (Some(left), Some(right)) => left == right,
        (None, None) => true,
        _ => false,
    }
}

/// Return whether one optional value is truthy (`cli.py:1125`).
fn truthy(value: Option<&Value>) -> bool {
    value.is_some_and(is_truthy)
}

/// Return the value when it is truthy, or null (`cli.py:1137`).
fn or_null(value: Value) -> Value {
    if is_truthy(&value) {
        value
    } else {
        Value::Null
    }
}

// ------------------------------------------------------------ raw reads

/// Set the description that stands in for a failed action without one.
const MISSING_ACTION_DESCRIPTION: &str = "action failed without a description";

/// List the inherited option ids that `commands` omits (`cli.py:278-279`).
///
/// The oracle filters the five output options; the target also omits the
/// root-global flags, because clap marks them global on every leaf. The check
/// reads the clap id, so a leaf option that reuses a global long name, such as
/// `wifi set --password`, still appears in the row.
const INHERITED_OPTIONS: [&str; 13] = [
    "host",
    "user",
    "password",
    "config",
    "output",
    "color",
    "fields",
    "where_",
    "limit",
    "show_secrets",
    "dry_run",
    "yes",
    "no_cache",
];

/// Read several xpaths through the raw action primitive.
impl Session {
    /// Send one `getValue` action per xpath and return one outcome per xpath.
    ///
    /// # Errors
    ///
    /// Return the mapped API error; a session error also clears the cache.
    async fn request_actions(&mut self, xpaths: &[String]) -> Result<Vec<ActionOutcome>, CliError> {
        let actions = xpaths
            .iter()
            .map(|xpath| Action::get_value(xpath))
            .collect();
        match self.client.execute_actions(actions).await {
            Ok(outcomes) => Ok(outcomes),
            Err(error) => Err(self.fail(error)),
        }
    }
}

/// Map one failed action to the oracle's typed router error
/// (`saltrouter_cli/client.py:67-77`; `cli.py:218-220`).
pub(crate) fn action_error(outcome: &ActionOutcome) -> ApiError {
    let description = outcome
        .error
        .as_ref()
        .and_then(|error| error.description.clone())
        .unwrap_or_else(|| MISSING_ACTION_DESCRIPTION.to_owned());
    ApiError::Router(RouterError {
        description,
        code: outcome.error.as_ref().and_then(|error| error.code),
        xpath: outcome.xpath.clone(),
    })
}

/// Return the description of a failed action, or null when it has none.
fn error_description(outcome: &ActionOutcome) -> Value {
    outcome
        .error
        .as_ref()
        .and_then(|error| error.description.clone())
        .map_or(Value::Null, Value::String)
}

/// Build the `{xpath: value}` map of the multi-xpath `get`
/// (`cli.py:327-332`).
pub(crate) fn multi_value(
    xpaths: &[String],
    outcomes: impl IntoIterator<Item = ActionOutcome>,
) -> Value {
    let mut map = Map::new();
    for (requested, outcome) in xpaths.iter().zip(outcomes) {
        let ActionOutcome {
            xpath,
            ok,
            value,
            error,
            ..
        } = outcome;
        let key = xpath.unwrap_or_else(|| requested.clone());
        let value = if ok {
            value.map_or(Value::Null, unwrap_single)
        } else {
            json!({
                "error": error
                    .and_then(|error| error.description)
                    .map_or(Value::Null, Value::String),
            })
        };
        map.insert(key, value);
    }
    Value::Object(map)
}

/// Run `tree [XPATH] [-d N]` (`cli.py:335-342`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_tree(
    context: &RunContext<'_>,
    xpath: &str,
    depth: i64,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let mut outcomes = session.request_actions(&[xpath.to_owned()]).await?;
    let outcome = match outcomes.len() {
        1 => outcomes.pop(),
        _ => None,
    };
    let Some(outcome) = outcome else {
        return Err(CliError::Api(ApiError::Protocol(
            "expected one getValue outcome".to_owned(),
        )));
    };
    let value = if outcome.ok {
        outcome.value.map_or(Value::Null, unwrap_single)
    } else {
        return Err(CliError::Api(action_error(&outcome)));
    };
    let row = summarize(&value, depth);
    session.render(context, &row)
}

/// Build the shape-only view of one subtree (`output.py:145-161`).
///
/// A scalar stays as it is. A container below the cut collapses to its count,
/// so a caller never sees a value that it did not ask to expand.
#[must_use]
fn summarize(value: &Value, depth: i64) -> Value {
    match value {
        Value::Object(object) => {
            if depth <= 0 {
                return Value::String(format!("{{{} keys}}", object.len()));
            }
            Value::Object(
                object
                    .iter()
                    .map(|(key, value)| (key.clone(), summarize(value, depth - 1)))
                    .collect(),
            )
        }
        Value::Array(items) => {
            if depth <= 0 || items.is_empty() {
                return Value::String(format!("[{} items]", items.len()));
            }
            list_summary(items, depth)
        }
        other => other.clone(),
    }
}

/// Build the summary of one non-empty list (`output.py:154-160`).
fn list_summary(items: &[Value], depth: i64) -> Value {
    let first = items.first().unwrap_or(&Value::Null);
    let mut row = Map::new();
    row.insert("_len".to_owned(), Value::from(items.len()));
    let id_key = ["Alias", "Name", "uid"]
        .into_iter()
        .find(|key| first.get(*key).is_some());
    if let Some(key) = id_key {
        let ids = items
            .iter()
            .filter_map(Value::as_object)
            .map(|item| item.get(key).cloned().unwrap_or(Value::Null))
            .take(MAX_IDS)
            .collect();
        row.insert("_ids".to_owned(), Value::Array(ids));
    }
    row.insert("_item".to_owned(), summarize(first, depth - 1));
    Value::Object(row)
}

/// Run `describe XPATH...` (`cli.py:344-374`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_describe(
    context: &RunContext<'_>,
    xpaths: &[String],
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let outcomes = session.request_actions(xpaths).await?;
    let rows: Vec<Value> = outcomes.into_iter().map(describe_row).collect();
    let row = match rows.as_slice() {
        [only] => only.clone(),
        _ => Value::Array(rows),
    };
    session.render(context, &row)
}

/// Project one `describe` row (`cli.py:353-373`).
#[must_use]
fn describe_row(outcome: ActionOutcome) -> Value {
    if !outcome.ok {
        let error = error_description(&outcome);
        let xpath = outcome.xpath.map_or(Value::Null, Value::String);
        return json!({"xpath": xpath, "error": error});
    }
    let capability = outcome.capability.as_ref().and_then(Value::as_object);
    let flags = capability
        .and_then(|capability| capability.get("flags"))
        .and_then(Value::as_object);
    let restrictions = capability
        .and_then(|capability| capability.get("restrictions"))
        .and_then(Value::as_object);
    let value = outcome.value.map_or(Value::Null, unwrap_single);
    let value = if value.is_object() || value.is_array() {
        Value::String("<node>".to_owned())
    } else {
        value
    };
    let xpath = outcome.xpath.map_or(Value::Null, Value::String);
    let mut row = Map::new();
    row.insert("xpath".to_owned(), xpath);
    row.insert("value".to_owned(), value);
    row.insert("type".to_owned(), describe_type(capability));
    row.insert(
        "writable".to_owned(),
        Value::Bool(
            truthy(flags.and_then(|flags| flags.get("config")))
                && !truthy(flags.and_then(|flags| flags.get("read-only"))),
        ),
    );
    row.insert("kind".to_owned(), describe_kind(flags));
    if let Some(enumeration) = describe_enum(restrictions) {
        row.insert("enum".to_owned(), enumeration);
    }
    for key in [
        "min-value",
        "max-value",
        "min-length",
        "max-length",
        "pattern",
    ] {
        if let Some(value) = restrictions.and_then(|restrictions| restrictions.get(key)) {
            row.insert(key.to_owned(), value.clone());
        }
    }
    if let Some(default) = capability.and_then(|capability| capability.get("default-value")) {
        row.insert("default".to_owned(), default.clone());
    }
    Value::Object(row)
}

/// Return the first `xmo:` type of one capability, stripped of its prefix.
fn describe_type(capability: Option<&Map<String, Value>>) -> Value {
    capability
        .and_then(|capability| capability.get("type"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .split_whitespace()
        .find_map(|name| name.strip_prefix("xmo:"))
        .map_or(Value::Null, |name| Value::String(name.to_owned()))
}

/// Return the first present capability flag among the three kinds.
fn describe_kind(flags: Option<&Map<String, Value>>) -> Value {
    ["statistic", "key", "config"]
        .into_iter()
        .find(|name| truthy(flags.and_then(|flags| flags.get(*name))))
        .map_or(Value::Null, |name| Value::String(name.to_owned()))
}

/// Return the enum names of one capability, or `None` when it has none.
fn describe_enum(restrictions: Option<&Map<String, Value>>) -> Option<Value> {
    let values = restrictions
        .and_then(|restrictions| restrictions.get("enum-values"))
        .and_then(Value::as_array)?;
    if values.is_empty() {
        return None;
    }
    Some(Value::Array(
        values
            .iter()
            .map(|value| value.get("name").cloned().unwrap_or(Value::Null))
            .collect(),
    ))
}

/// Run `commands` (`cli.py:272-293`).
///
/// # Errors
///
/// Return the output pipeline error.
pub(crate) fn run_commands(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let rows = command_rows_in(&Cli::command(), "");
    finish(&Value::Array(rows), Vec::new(), context.options)
}

/// Walk one command node and return one row per leaf.
///
/// A command whose subcommand is optional, such as `time` and `dns`, also
/// yields its own row, so the read form stays visible beside its `set` leaf.
fn command_rows_in(command: &clap::Command, prefix: &str) -> Vec<Value> {
    if command.get_subcommands().next().is_none() {
        return vec![command_row(command, prefix)];
    }
    let mut rows = Vec::new();
    if !prefix.is_empty() && !command.is_subcommand_required_set() {
        rows.push(command_row(command, prefix));
    }
    rows.extend(command.get_subcommands().flat_map(|child| {
        let name = format!("{prefix} {}", child.get_name()).trim().to_owned();
        command_rows_in(child, &name)
    }));
    rows
}

/// Build one leaf row with its arguments, options and first help line.
fn command_row(command: &clap::Command, prefix: &str) -> Value {
    let mut args = Vec::new();
    let mut opts = Vec::new();
    for argument in command.get_arguments() {
        if INHERITED_OPTIONS.contains(&argument.get_id().as_str()) {
            continue;
        }
        if argument.is_positional() {
            args.push(Value::String(positional_label(argument)));
        } else {
            opts.push(Value::String(option_label(argument)));
        }
    }
    json!({
        "cmd": prefix,
        "args": args,
        "opts": opts,
        "help": help_line(command),
    })
}

/// Return the oracle's label for one positional argument (`cli.py:285`).
///
/// A `target_` prefix marks a positional whose clap id must not collide with a
/// root-global flag, so the label drops it. The `diag` host is such a
/// positional, because the root owns `--host`.
fn positional_label(argument: &clap::Arg) -> String {
    let id = argument.get_id().as_str();
    let id = id.strip_prefix("target_").unwrap_or(id);
    let mut label = id.to_uppercase();
    if argument
        .get_num_args()
        .is_some_and(|range| range.max_values() > 1)
    {
        label.push_str("...");
    }
    if !argument.is_required_set() {
        label.push('?');
    }
    label
}

/// Return the oracle's label for one option (`cli.py:287-293`).
fn option_label(argument: &clap::Arg) -> String {
    let mut label = match (argument.get_short(), argument.get_long()) {
        (Some(short), Some(long)) => format!("-{short}/--{long}"),
        (None, Some(long)) => format!("--{long}"),
        (Some(short), None) => format!("-{short}"),
        (None, None) => String::new(),
    };
    if argument.get_action().takes_values() {
        label.push('=');
        label.push_str(&option_value_name(argument));
    }
    label
}

/// Return the value name that one option shows after `=`.
fn option_value_name(argument: &clap::Arg) -> String {
    argument.get_value_names().map_or_else(
        || argument.get_id().as_str().to_uppercase(),
        |names| {
            names.first().map_or_else(
                || argument.get_id().as_str().to_uppercase(),
                ToString::to_string,
            )
        },
    )
}

/// Return the first line of one command's help text.
fn help_line(command: &clap::Command) -> String {
    command
        .get_about()
        .map(ToString::to_string)
        .map(|text| text.lines().next().unwrap_or_default().trim().to_owned())
        .unwrap_or_default()
}

/// Run `paths TERMS...`, which reports the unbundled catalog.
///
/// `gui_xpaths.json` is not bundled (`PARITY.md` §7.2 named exclusion), so the
/// command exists but always returns the typed error instead of a panic or
/// stub data (`DESIGN.md` §12.5).
///
/// # Errors
///
/// Always return [`ApiError::UnknownPath`] with "catalog unavailable"; the
/// command exits 4 and never panics.
pub(crate) fn run_paths(
    _context: &RunContext<'_>,
    _terms: &[String],
) -> Result<RunOutput, CliError> {
    Err(CliError::Api(ApiError::UnknownPath(
        "catalog unavailable".to_owned(),
    )))
}

// ---------------------------------------------------------------- writes

/// Name the batch gate in its confirmation message (`cli.py:460`).
const BATCH_WHAT: &str = "batch";

/// Name the methods that a default write gate confirms (`cli.py:459`).
///
/// `batch`, `delete` and every other single write use this set. `rpc` narrows
/// it to [`RPC_GUARDED_METHODS`], because the oracle never confirms
/// `deleteChild` for that leaf (`cli.py:433`; `DESIGN.md` §12.4).
pub(crate) const GUARDED_METHODS: [&str; 3] = ["deleteChild", "reboot", "reinitialize"];

/// Name the methods that the `rpc` gate confirms (`cli.py:433`).
pub(crate) const RPC_GUARDED_METHODS: [&str; 2] = ["reboot", "reinitialize"];

/// Select whether a dry-run preview prints a secret value.
///
/// `--show-secrets` is the explicit opt-in; without it the preview replaces the
/// value with `***`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PreviewSecrets {
    /// Replace the secret value with `***`.
    Redact,
    /// Print the real value because the operator passed `--show-secrets`.
    Reveal,
}

impl PreviewSecrets {
    /// Select the policy from the global `--show-secrets` flag.
    fn from_flag(show_secrets: bool) -> Self {
        if show_secrets {
            Self::Reveal
        } else {
            Self::Redact
        }
    }

    /// Return whether the preview prints the real value.
    fn reveals(self) -> bool {
        matches!(self, Self::Reveal)
    }
}

/// Select the confirmation shape of one write run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteKind {
    /// Report a batch confirmation, whose oracle envelope carries no actions.
    Batch,
    /// Report a single `delete` confirmation.
    Delete,
    /// Report any other single-leaf confirmation.
    Other,
}

/// Select the options of one write run (`cli.py:129-140`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WriteGate {
    /// Set whether the run previews its actions instead of sending them.
    pub(crate) dry_run: bool,
    /// Set whether the caller confirmed a destructive action.
    pub(crate) yes: bool,
    /// Set the name that the confirmation message uses.
    pub(crate) what: String,
    /// Set whether the run always needs `--yes`, whatever the wire method.
    ///
    /// The oracle passes `yes=yes` to `system` writes, so a leaf such as
    /// `system password` gates even though `changeClearPassword` is not in the
    /// destructive method set (`cli.py:1643-1664`).
    pub(crate) requires_confirmation: bool,
    /// Set the methods that this run confirms without `--yes`.
    ///
    /// The default and the batch gate use [`GUARDED_METHODS`]; `rpc` uses
    /// [`RPC_GUARDED_METHODS`] (`DESIGN.md` §12.4).
    pub(crate) guarded_methods: &'static [&'static str],
    /// Set whether a dry-run preview prints a secret value.
    pub(crate) secrets: PreviewSecrets,
    /// Select the confirmation shape, so no string comparison picks it.
    pub(crate) kind: WriteKind,
}

impl WriteGate {
    /// Build the gate from the global flags.
    fn from_context(context: &RunContext<'_>, what: &str) -> Self {
        Self {
            dry_run: context.global.dry_run,
            yes: context.global.yes,
            what: what.to_owned(),
            requires_confirmation: false,
            guarded_methods: &GUARDED_METHODS,
            secrets: PreviewSecrets::from_flag(context.options.show_secrets),
            kind: WriteKind::Other,
        }
    }

    /// Build the gate of the `rpc` leaf, which confirms only the two disruptive
    /// methods (`cli.py:433`).
    fn rpc(context: &RunContext<'_>, what: &str) -> Self {
        Self {
            guarded_methods: &RPC_GUARDED_METHODS,
            ..Self::from_context(context, what)
        }
    }

    /// Build the gate of the `batch` leaf, whose error carries no action list.
    fn batch(context: &RunContext<'_>) -> Self {
        Self {
            kind: WriteKind::Batch,
            ..Self::from_context(context, BATCH_WHAT)
        }
    }

    /// Build the gate of the `delete` leaf.
    fn delete(context: &RunContext<'_>) -> Self {
        Self {
            kind: WriteKind::Delete,
            ..Self::from_context(context, "delete")
        }
    }

    /// Build a gate that always needs `--yes` unless the run previews
    /// (`cli.py:129-140`).
    fn confirm_always(context: &RunContext<'_>, what: &str) -> Self {
        Self {
            requires_confirmation: true,
            ..Self::from_context(context, what)
        }
    }

    /// Return whether this run confirms one wire method.
    fn guards(&self, method: &str) -> bool {
        self.guarded_methods.contains(&method)
    }

    /// Return the confirmation message for a destructive action.
    fn message(&self) -> String {
        if self.kind == WriteKind::Batch {
            return "batch contains destructive actions; re-run with --yes".to_owned();
        }
        format!(
            "{} is destructive; re-run with --yes (or --dry-run to preview)",
            self.what
        )
    }
}

/// Render the dry-run preview or raise the confirmation error.
///
/// The preview comes first, because the oracle previews a destructive action
/// without `--yes` (`cli.py:129-140`).
fn write_gate(actions: &[Action], gate: &WriteGate) -> Result<Option<Value>, CliError> {
    if gate.dry_run {
        return write_preview(actions, gate.secrets).map(Some);
    }
    let destructive = gate.requires_confirmation
        || actions
            .iter()
            .any(|action| gate.guards(action_method(action)));
    if destructive && !gate.yes {
        let actions = if gate.kind == WriteKind::Batch {
            None
        } else {
            // A confirmation envelope is an error path, so the output
            // redaction never runs on it. Redact the key-suffixed secrets here,
            // at every depth, or `system password` leaks both credentials.
            Some(crate::output::redact(&write_action_values(actions)?))
        };
        return Err(CliError::Confirmation {
            message: gate.message(),
            actions,
        });
    }
    Ok(None)
}

/// Build the `{dry_run:true,actions:[...]}` preview (`cli.py:131-133`).
///
/// The output pipeline redacts key-suffixed secrets, but a `setValue` carries
/// its secret as `parameters.value` under an xpath that names it. Replace that
/// value here, so a preview never prints a new Wi-Fi or DDNS secret, unless the
/// operator passed `--show-secrets` as the explicit opt-in.
fn write_preview(actions: &[Action], secrets: PreviewSecrets) -> Result<Value, CliError> {
    let mut values = write_action_values(actions)?;
    if !secrets.reveals() {
        redact_xpath_secrets(&mut values);
    }
    Ok(json!({"dry_run": true, "actions": values}))
}

/// Replace `parameters.value` of every `setValue` whose xpath names a secret.
fn redact_xpath_secrets(actions: &mut Value) {
    let Some(items) = actions.as_array_mut() else {
        return;
    };
    for action in items {
        let Some(object) = action.as_object_mut() else {
            continue;
        };
        if object.get("method").and_then(Value::as_str) != Some("setValue") {
            continue;
        }
        let secret = object
            .get("xpath")
            .and_then(Value::as_str)
            .is_some_and(is_secret_xpath);
        if !secret {
            continue;
        }
        if let Some(parameters) = object.get_mut("parameters").and_then(Value::as_object_mut)
            && let Some(value) = parameters.get_mut("value")
        {
            *value = Value::String(crate::output::REDACTED.to_owned());
        }
    }
}

/// Return whether one xpath names a secret leaf that a `setValue` writes.
fn is_secret_xpath(xpath: &str) -> bool {
    let lower = xpath.to_lowercase();
    ["password", "keypassphrase", "passphrase", "secret", "key"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

/// Serialize the actions the way the oracle prints them.
fn write_action_values(actions: &[Action]) -> Result<Value, CliError> {
    serde_json::to_value(actions)
        .map_err(|error| CliError::Usage(format!("cannot render the actions: {error}")))
}

/// Return the wire method of one action.
fn action_method(action: &Action) -> &str {
    match action {
        Action::GetValue { .. } => "getValue",
        Action::SetValue { .. } => "setValue",
        Action::AddChild { .. } => "addChild",
        Action::DeleteChild { .. } => "deleteChild",
        Action::Rpc { method, .. } => method,
        Action::Login { .. } => "logIn",
        Action::Logout => "logOut",
    }
}

/// Build the `{ok:true}` payload of a successful write (`cli.py:141-146`).
fn write_payload(outcomes: &[ActionOutcome]) -> Result<Value, CliError> {
    if let Some(failed) = outcomes.iter().find(|outcome| !outcome.ok) {
        return Err(CliError::Api(action_error(failed)));
    }
    let extra = outcomes
        .iter()
        .filter_map(|outcome| outcome.parameters.as_ref())
        .filter(|parameters| is_truthy(parameters))
        .collect::<Vec<&Value>>();
    let mut payload = Map::new();
    payload.insert("ok".to_owned(), Value::Bool(true));
    match extra.as_slice() {
        [] => {}
        [only] => {
            payload.insert("result".to_owned(), (*only).clone());
        }
        many => {
            payload.insert(
                "result".to_owned(),
                Value::Array(many.iter().map(|value| (*value).clone()).collect()),
            );
        }
    }
    Ok(Value::Object(payload))
}

/// Project one batch outcome the way the oracle does (`cli.py:461-462`).
fn outcome_row(outcome: &ActionOutcome) -> Value {
    let mut row = Map::new();
    row.insert("method".to_owned(), Value::String(outcome.method.clone()));
    row.insert(
        "xpath".to_owned(),
        outcome.xpath.clone().map_or(Value::Null, Value::String),
    );
    row.insert("ok".to_owned(), Value::Bool(outcome.ok));
    if !outcome.ok {
        let (code, description) = outcome.error.as_ref().map_or((None, None), |error| {
            (error.code, error.description.clone())
        });
        row.insert(
            "error".to_owned(),
            json!({
                "code": code.map_or(Value::Null, Value::from),
                "description": description.map_or(Value::Null, Value::String),
            }),
        );
    } else if outcome.method == "getValue" {
        row.insert(
            "value".to_owned(),
            outcome.value.clone().unwrap_or(Value::Null),
        );
    } else {
        row.insert(
            "parameters".to_owned(),
            outcome.parameters.clone().unwrap_or_else(|| json!({})),
        );
    }
    Value::Object(row)
}

/// Parse one `set` value the way the oracle does (`cli.py:170-188`).
pub(crate) fn parse_value(raw: &str, kind: ValueKind) -> Result<Value, CliError> {
    match kind {
        ValueKind::Str => Ok(Value::String(raw.to_owned())),
        ValueKind::Int => raw
            .trim()
            .parse::<i64>()
            .map(Value::from)
            .map_err(|_| CliError::Usage(format!("not an integer: {raw}"))),
        ValueKind::Bool => parse_bool(raw),
        ValueKind::Json => {
            serde_json::from_str(raw).map_err(|error| CliError::Usage(error.to_string()))
        }
        ValueKind::Auto => {
            Ok(serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned())))
        }
    }
}

/// Parse one boolean word the way the oracle does (`cli.py:176-181`).
fn parse_bool(raw: &str) -> Result<Value, CliError> {
    match raw.to_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(Value::Bool(true)),
        "0" | "false" | "no" | "off" => Ok(Value::Bool(false)),
        _ => Err(CliError::Usage(format!("not a boolean: {raw}"))),
    }
}

/// Parse the `KEY=VAL` RPC parameters (`cli.py:191-198`).
pub(crate) fn parse_kv(pairs: &[String]) -> Result<Value, CliError> {
    let mut parameters = Map::new();
    for pair in pairs {
        let Some((key, value)) = pair.split_once('=') else {
            return Err(CliError::Usage(format!("expected key=value, got {pair}")));
        };
        parameters.insert(key.to_owned(), parse_value(value, ValueKind::Auto)?);
    }
    Ok(Value::Object(parameters))
}

/// Parse the actions of one batch file (`cli.py:449-455`).
pub(crate) fn parse_batch_actions(value: &Value) -> Result<Vec<Action>, CliError> {
    let Value::Array(items) = value else {
        return Err(CliError::Usage(
            "batch input must be a JSON array of actions".to_owned(),
        ));
    };
    items.iter().map(parse_batch_action).collect()
}

/// Parse one batch action object.
fn parse_batch_action(item: &Value) -> Result<Action, CliError> {
    let Some(method) = item.get("method").and_then(Value::as_str) else {
        return Err(CliError::Usage(
            "each batch action needs a method".to_owned(),
        ));
    };
    let xpath = item
        .get("xpath")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let parameters = item.get("parameters");
    let options = item.get("options").cloned();
    match method {
        "getValue" => Ok(Action::get_value_with_options(xpath, options)),
        "setValue" => Ok(Action::set_value_with_options(
            xpath,
            batch_value(parameters)?,
            options,
        )),
        "addChild" => {
            let value = batch_value(parameters)?;
            let uid = parameters
                .and_then(|parameters| parameters.get("uid"))
                .and_then(Value::as_i64);
            Ok(Action::add_child(xpath, value, uid))
        }
        "deleteChild" => Ok(Action::delete_child(xpath)),
        _ => Ok(Action::rpc(Some(xpath), method, parameters.cloned())),
    }
}

/// Return the `value` of one batch action's parameters.
fn batch_value(parameters: Option<&Value>) -> Result<Value, CliError> {
    parameters
        .and_then(|parameters| parameters.get("value"))
        .cloned()
        .ok_or_else(|| {
            CliError::Usage("a setValue or addChild action needs parameters.value".to_owned())
        })
}

/// Run `set XPATH VALUE [-t KIND] [--dry-run]` (`cli.py:376-394`).
///
/// # Errors
///
/// Return the parse, client-build, login, write or pipeline error.
#[expect(
    clippy::too_many_arguments,
    reason = "the four arguments are the oracle's set arguments"
)]
pub(crate) async fn run_set(
    context: &RunContext<'_>,
    xpath: &str,
    value: &str,
    kind: ValueKind,
) -> Result<RunOutput, CliError> {
    let value = parse_value(value, kind)?;
    let actions = vec![Action::set_value(xpath, value)];
    Session::write(context, actions, WriteGate::from_context(context, "set")).await
}

/// Run `add XPATH VALUE_JSON [--uid N] [--dry-run]` (`cli.py:395-405`).
///
/// # Errors
///
/// Return the JSON parse, client-build, login, write or pipeline error.
#[expect(
    clippy::too_many_arguments,
    reason = "the four arguments are the oracle's add arguments"
)]
pub(crate) async fn run_add(
    context: &RunContext<'_>,
    xpath: &str,
    value_json: &str,
    uid: Option<i64>,
) -> Result<RunOutput, CliError> {
    let value =
        serde_json::from_str(value_json).map_err(|error| CliError::Usage(error.to_string()))?;
    let actions = vec![Action::add_child(xpath, value, uid)];
    Session::write(context, actions, WriteGate::from_context(context, "add")).await
}

/// Run `delete XPATH [--dry-run] [--yes]` (`cli.py:406-415`).
///
/// # Errors
///
/// Return the confirmation, client-build, login, write or pipeline error.
pub(crate) async fn run_delete(
    context: &RunContext<'_>,
    xpath: &str,
) -> Result<RunOutput, CliError> {
    let actions = vec![Action::delete_child(xpath)];
    Session::write(context, actions, WriteGate::delete(context)).await
}

/// Run `rpc XPATH METHOD [KEY=VAL...] [--json JSON] [--dry-run] [--yes]`
/// (`cli.py:416-441`).
///
/// # Errors
///
/// Return the parameter parse, confirmation, client-build, login, write or
/// pipeline error.
#[expect(
    clippy::too_many_arguments,
    reason = "the five arguments are the oracle's rpc arguments"
)]
pub(crate) async fn run_rpc(
    context: &RunContext<'_>,
    xpath: &str,
    method: &str,
    params: &[String],
    params_json: Option<&str>,
) -> Result<RunOutput, CliError> {
    let parameters = match params_json.filter(|text| !text.is_empty()) {
        Some(text) => {
            serde_json::from_str(text).map_err(|error| CliError::Usage(error.to_string()))?
        }
        None => parse_kv(params)?,
    };
    let parameters = if method == "reboot" {
        json!({"source": "GUI"})
    } else {
        parameters
    };
    let actions = vec![Action::rpc(Some(xpath), method, Some(parameters))];
    Session::write(context, actions, WriteGate::rpc(context, method)).await
}

/// Run `batch FILE [--dry-run] [--yes]` (`cli.py:442-462`).
///
/// # Errors
///
/// Return the file-read, JSON parse, confirmation, client-build, login, write
/// or pipeline error.
pub(crate) async fn run_batch(
    context: &RunContext<'_>,
    path: &Path,
) -> Result<RunOutput, CliError> {
    let text = read_batch_file(path).await?;
    let value: Value =
        serde_json::from_str(&text).map_err(|error| CliError::Usage(error.to_string()))?;
    let actions = parse_batch_actions(&value)?;
    Session::batch(context, actions, WriteGate::batch(context)).await
}

/// Read one batch file without blocking the async runtime.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the file cannot be read.
async fn read_batch_file(path: &Path) -> Result<String, CliError> {
    let target = path.to_path_buf();
    let label = path.display().to_string();
    tokio::task::spawn_blocking(move || std::fs::read_to_string(&target))
        .await
        .map_err(|error| CliError::Usage(format!("cannot read {label}: {error}")))?
        .map_err(|error| CliError::Usage(format!("cannot read {label}: {error}")))
}

// ---------------------------------------------------------------- group writes

/// Set the WAN interface predicate of a port-forwarding rule (`cli.py:1116`).
const WAN_INTERFACE: &str = "Device/IP/Interfaces/Interface[IP_DATA]";
/// Set the firewall interface list xpath (`cli.py:1327`).
const FIREWALL_INTERFACES_XPATH: &str = "Device/Firewall/Interfaces";
/// Set the dynamic DNS client xpath (`cli.py:1386`).
const DDNS_CLIENT_XPATH: &str = r#"Device/Services/DynamicDNS/Clients/Client[@uid="1"]"#;
/// Set the usage text of a leaf without any change option (`cli.py:761`).
const NOTHING_TO_CHANGE: &str = "nothing to change; pass at least one option";

/// Hold the optional parameters of `wifi set` (`cli.py:729-762`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WifiSetOptions {
    /// Set the new network name.
    pub(crate) ssid: Option<String>,
    /// Set the new WPA passphrase.
    pub(crate) password: Option<String>,
    /// Set the security mode.
    pub(crate) security: Option<String>,
    /// Set the network enable state.
    pub(crate) enable: Option<bool>,
    /// Set whether the SSID is hidden.
    pub(crate) hidden: Option<bool>,
    /// Set client isolation.
    pub(crate) isolation: Option<bool>,
    /// Set whether WPS is allowed.
    pub(crate) wps: Option<bool>,
    /// Set WMM on the access point.
    pub(crate) wmm: Option<bool>,
    /// Set U-APSD on the access point.
    pub(crate) uapsd: Option<bool>,
    /// Set direct multicast on the access point.
    pub(crate) direct_multicast: Option<bool>,
}

/// Hold the optional parameters of `wifi radio-set` (`cli.py:788-813`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WifiRadioSetOptions {
    /// Set the channel number or `auto`.
    pub(crate) channel: Option<String>,
    /// Set the channel bandwidth.
    pub(crate) bandwidth: Option<String>,
    /// Set the radio enable state.
    pub(crate) enable: Option<bool>,
    /// Set the transmit power percent.
    pub(crate) power: Option<i64>,
    /// Set the auto-channel refresh period.
    pub(crate) auto_channel_refresh: Option<String>,
    /// Set the extension channel.
    pub(crate) extension_channel: Option<String>,
    /// Set the guard interval.
    pub(crate) guard_interval: Option<String>,
    /// Set the beacon period.
    pub(crate) beacon_period: Option<String>,
    /// Set the DTIM period.
    pub(crate) dtim_period: Option<String>,
    /// Set the fragmentation threshold.
    pub(crate) frag_threshold: Option<String>,
    /// Set the RTS threshold.
    pub(crate) rts_threshold: Option<String>,
    /// Set the retry limit.
    pub(crate) retry_limit: Option<String>,
    /// Set the long retry limit.
    pub(crate) long_retry_limit: Option<String>,
    /// Set the preamble type.
    pub(crate) preamble: Option<String>,
    /// Set packet aggregation.
    pub(crate) packet_aggregation: Option<bool>,
    /// Set the MCS index.
    pub(crate) mcs: Option<String>,
}

/// Hold the optional parameters of `wifi steering set`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WifiSteeringOptions {
    /// Set the band-steering enable state.
    pub(crate) enable: Option<bool>,
    /// Set the BSD scheme number.
    pub(crate) bsd_scheme: Option<String>,
    /// Set BSS transition.
    pub(crate) bss_transition: Option<bool>,
    /// Set legacy band steering.
    pub(crate) legacy_band_steering: Option<bool>,
    /// Set the bounce window time.
    pub(crate) bounce_window: Option<String>,
    /// Set the bounce count.
    pub(crate) bounce_counts: Option<String>,
    /// Set the bounce dwell time.
    pub(crate) bounce_dwell: Option<String>,
    /// Set the PHY rate.
    pub(crate) phy_rate: Option<String>,
    /// Set the slowest-link airtime.
    pub(crate) slowest_link_airtime: Option<String>,
    /// Set the message-level debug flag.
    pub(crate) debug: Option<bool>,
}

/// Hold the optional parameters of `wifi mac-filter set`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MacFilterOptions {
    /// Set the MAC-filtering mode.
    pub(crate) mode: Option<String>,
    /// Set the MAC addresses to add.
    pub(crate) add: Vec<String>,
    /// Set the MAC addresses to remove.
    pub(crate) remove: Vec<String>,
    /// Clear the whole address list.
    pub(crate) clear: bool,
}

impl MacFilterOptions {
    /// Return whether no change option was supplied.
    fn is_empty(&self) -> bool {
        self.mode.is_none() && self.add.is_empty() && self.remove.is_empty() && !self.clear
    }

    /// Return whether a list change was requested.
    fn has_list_change(&self) -> bool {
        self.clear || !self.add.is_empty() || !self.remove.is_empty()
    }
}

/// Hold the optional parameters of `firewall set`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FirewallSetOptions {
    /// Set port-scan detection.
    pub(crate) port_scan_detection: Option<bool>,
    /// Set fragmented-packet blocking.
    pub(crate) block_fragmented: Option<bool>,
}

/// Hold the optional parameters of `time set`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TimeSetOptions {
    /// Set the NTP enable state.
    pub(crate) enable: Option<bool>,
    /// Hold the flat `NUMBER HOST` pairs of every `--server` option.
    pub(crate) servers: Vec<String>,
    /// Set the POSIX time zone.
    pub(crate) timezone: Option<String>,
    /// Set the sync interval.
    pub(crate) sync_interval: Option<String>,
}

/// Hold the optional parameters of `dns set`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DnsSetOptions {
    /// Set the DNS relay enable state.
    pub(crate) relay_enable: Option<bool>,
    /// Set the DNS client enable state.
    pub(crate) client_enable: Option<bool>,
    /// Set the relay cache size.
    pub(crate) cache_size: Option<String>,
    /// Set the forwarding uid to change.
    pub(crate) forward_uid: Option<String>,
    /// Set the forwarding server address.
    pub(crate) forward_server: Option<String>,
    /// Set the forwarding enable state.
    pub(crate) forward_enable: Option<bool>,
    /// Set the forwarding uid to delete.
    pub(crate) forward_remove: Option<String>,
}

/// Hold the optional parameters of `dhcp set` (`cli.py:1085-1110`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DhcpSetOptions {
    /// Set the DHCP server enable state.
    pub(crate) enable: Option<bool>,
    /// Set the first pool address.
    pub(crate) start: Option<String>,
    /// Set the last pool address.
    pub(crate) end: Option<String>,
    /// Set the lease time in seconds.
    pub(crate) lease_time: Option<i64>,
    /// Set the DNS servers handed out.
    pub(crate) dns: Option<String>,
    /// Set the domain name handed out.
    pub(crate) domain: Option<String>,
}

/// Hold the parameters of `portfw add` (`cli.py:1166-1199`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PortfwAddOptions {
    /// Set the LAN target IP or known host.
    pub(crate) ip: String,
    /// Set the external port or range.
    pub(crate) ext_port: String,
    /// Set the internal start port.
    pub(crate) int_port: Option<i64>,
    /// Set the protocol.
    pub(crate) proto: String,
    /// Set the description.
    pub(crate) desc: String,
    /// Set the one allowed source address.
    pub(crate) remote_host: String,
    /// Set whether the rule starts disabled.
    pub(crate) disabled: bool,
}

/// Hold the parameters of `firewall ping` (`cli.py:1319-1334`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FirewallPingOptions {
    /// Set whether ICMP echo is answered.
    pub(crate) state_on: bool,
    /// Set the interface alias.
    pub(crate) iface: String,
    /// Set whether the IPv6 leaf is written.
    pub(crate) v6: bool,
}

/// Hold the optional parameters of `ddns set` (`cli.py:1376-1402`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DdnsSetOptions {
    /// Set the client enable state.
    pub(crate) enable: Option<bool>,
    /// Set the provider name.
    pub(crate) service: Option<String>,
    /// Set the user name.
    pub(crate) username: Option<String>,
    /// Set the password.
    pub(crate) password: Option<String>,
    /// Set the host name.
    pub(crate) hostname: Option<String>,
}

/// Hold the target and options of one diagnostic probe (`cli.py:1509-1556`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DiagProbe {
    /// Set the target host.
    pub(crate) host: String,
    /// Set the probe count.
    pub(crate) count: i64,
    /// Set the source interface alias.
    pub(crate) iface: String,
}

/// Return the usage error of a leaf without any change option (`cli.py:761`).
fn nothing_to_change() -> CliError {
    CliError::Usage(NOTHING_TO_CHANGE.to_owned())
}

/// Quote one value for an xpath predicate, dropping any double quote
/// (`cli.py:155-157`).
fn quote_predicate(value: &str) -> String {
    format!("\"{}\"", value.replace('"', ""))
}

/// Return the uid of one resolved host.
///
/// # Errors
///
/// Return [`ApiError::Protocol`] when the host carries no uid.
fn host_uid(host: &Device) -> Result<i64, CliError> {
    host.uid
        .ok_or_else(|| CliError::Api(ApiError::Protocol("host has no uid".to_owned())))
}

/// Build one host-leaf `setValue` action from the resolved uid.
fn host_leaf_action(uid: i64, leaf: &str, value: Value) -> Action {
    Action::set_value(
        &format!(r#"Device/Hosts/Hosts/Host[@uid="{uid}"]/{leaf}"#),
        value,
    )
}

/// Return the IPv4 address of one resolved host.
///
/// # Errors
///
/// Return [`ApiError::Protocol`] when the host carries no IPv4 address, so a
/// write never sends the `null` or empty-address sentinel as a target.
fn host_ipv4(host: &Device) -> Result<&str, CliError> {
    host.ip_address
        .as_deref()
        .filter(|address| !address.is_empty())
        .ok_or_else(|| CliError::Api(ApiError::Protocol("host has no IPv4 address".to_owned())))
}

/// Return the physical address of one resolved host.
///
/// # Errors
///
/// Return [`ApiError::Protocol`] when the host carries no physical address, so a
/// reservation never sends an empty `Chaddr`.
fn host_phys_address(host: &Device) -> Result<&str, CliError> {
    host.phys_address
        .as_deref()
        .filter(|address| !address.is_empty())
        .ok_or_else(|| {
            CliError::Api(ApiError::Protocol(
                "host has no physical address".to_owned(),
            ))
        })
}

/// Return the reservation MAC in the oracle's upper-case colon form
/// (`cli.py:1059`).
fn mac_for_reservation(mac: &str) -> String {
    mac.to_uppercase().replace('-', ":")
}

/// Return whether one text is a dotted IPv4 literal (`cli.py:1180,1263`).
fn is_ipv4_literal(text: &str) -> bool {
    let mut parts = text.split('.');
    (0..4).all(|_| parts.next().is_some_and(is_ipv4_octet)) && parts.next().is_none()
}

/// Return whether one text is a non-empty run of ASCII digits.
fn is_ipv4_octet(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
}

/// Parse one external port or range (`cli.py:1161-1163`).
///
/// # Errors
///
/// Return [`CliError::Usage`] when a bound is not an integer.
fn parse_port_range(spec: &str) -> Result<(i64, i64), CliError> {
    let (start, end) = match spec.split_once('-') {
        Some((start, end)) => (start, Some(end)),
        None => (spec, None),
    };
    let start = parse_port(start)?;
    let end = match end.filter(|end| !end.is_empty()) {
        Some(end) => parse_port(end)?,
        None => start,
    };
    Ok((start, end))
}

/// Parse one port bound.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the text is not an integer.
fn parse_port(raw: &str) -> Result<i64, CliError> {
    raw.trim()
        .parse::<i64>()
        .map_err(|_| CliError::Usage(format!("not an integer: {raw}")))
}

/// Return the next `PORTFW_RULE_n` number, or 1 when none exists
/// (`cli.py:1183,1195`).
fn next_portfw_number(mappings: &Value) -> i64 {
    let highest = list(Some(mappings))
        .into_iter()
        .filter_map(|mapping| {
            let alias = mapping.get("Alias")?.as_str()?;
            alias.strip_prefix("PORTFW_RULE_")?.parse::<i64>().ok()
        })
        .max();
    highest.unwrap_or(0).saturating_add(1)
}

/// Build the `addChild` value of one port-forwarding rule (`cli.py:1184-1199`).
///
/// # Errors
///
/// Return [`CliError::Usage`] when `--ext-port` is not an integer range.
fn portfw_rule(ip: &str, options: &PortfwAddOptions, mappings: &Value) -> Result<Value, CliError> {
    let (start, end) = parse_port_range(&options.ext_port)?;
    let mut rule = Map::new();
    rule.insert("Enable".to_owned(), Value::Bool(!options.disabled));
    rule.insert("Service".to_owned(), Value::String(options.desc.clone()));
    rule.insert(
        "Protocol".to_owned(),
        Value::String(options.proto.to_uppercase()),
    );
    if !options.desc.is_empty() {
        rule.insert(
            "Description".to_owned(),
            Value::String(options.desc.clone()),
        );
    }
    rule.insert(
        "RemoteHost".to_owned(),
        Value::String(options.remote_host.clone()),
    );
    rule.insert("InternalClient".to_owned(), Value::String(ip.to_owned()));
    rule.insert("ExternalPort".to_owned(), Value::from(start));
    rule.insert("ExternalPortEndRange".to_owned(), Value::from(end));
    rule.insert(
        "InternalPort".to_owned(),
        Value::from(options.int_port.unwrap_or(start)),
    );
    rule.insert(
        "ExternalInterface".to_owned(),
        Value::String(WAN_INTERFACE.to_owned()),
    );
    rule.insert(
        "Alias".to_owned(),
        Value::String(format!("PORTFW_RULE_{}", next_portfw_number(mappings))),
    );
    Ok(Value::Object(rule))
}

/// Build the `wifi set` actions from the supplied options (`cli.py:743-759`).
fn wifi_set_actions(ssid_alias: &str, ap_alias: &str, options: &WifiSetOptions) -> Vec<Action> {
    let ssid = format!(
        "Device/WiFi/SSIDs/SSID[Alias={}]",
        quote_predicate(ssid_alias)
    );
    let ap = format!(
        "Device/WiFi/AccessPoints/AccessPoint[Alias={}]",
        quote_predicate(ap_alias)
    );
    let mut actions = Vec::new();
    if let Some(value) = &options.ssid {
        actions.push(Action::set_value(
            &format!("{ssid}/SSID"),
            Value::String(value.clone()),
        ));
    }
    actions.extend(wifi_security_actions(&ap, options));
    if let Some(value) = options.enable {
        actions.push(Action::set_value(
            &format!("{ssid}/Enable"),
            Value::Bool(value),
        ));
    }
    actions.extend(wifi_feature_actions(&ap, options));
    actions
}

/// Build the password and security actions of `wifi set` (`cli.py:748-751`).
fn wifi_security_actions(ap: &str, options: &WifiSetOptions) -> Vec<Action> {
    let mut actions = Vec::new();
    if let Some(value) = &options.password {
        actions.push(Action::set_value(
            &format!("{ap}/Security/KeyPassphrase"),
            Value::String(value.clone()),
        ));
    }
    if let Some(value) = &options.security {
        actions.push(Action::set_value(
            &format!("{ap}/Security/ModeEnabled"),
            Value::String(value.to_uppercase()),
        ));
    }
    actions
}

/// Build the hidden, isolation, WPS and AP-extra actions of `wifi set`
/// (`cli.py:754-759`).
fn wifi_feature_actions(ap: &str, options: &WifiSetOptions) -> Vec<Action> {
    let mut actions = Vec::new();
    if let Some(value) = options.hidden {
        actions.push(Action::set_value(
            &format!("{ap}/SSIDAdvertisementEnabled"),
            Value::Bool(!value),
        ));
    }
    if let Some(value) = options.isolation {
        actions.push(Action::set_value(
            &format!("{ap}/IsolationEnable"),
            Value::Bool(value),
        ));
    }
    if let Some(value) = options.wps {
        actions.push(Action::set_value(
            &format!("{ap}/WPS/Enable"),
            Value::Bool(value),
        ));
    }
    push_bool_action(&mut actions, &format!("{ap}/WMMEnable"), options.wmm);
    push_bool_action(&mut actions, &format!("{ap}/UAPSDEnable"), options.uapsd);
    push_bool_action(
        &mut actions,
        &format!("{ap}/DirectMulticast"),
        options.direct_multicast,
    );
    actions
}

/// Return the access-point xpath for one alias.
fn ap_xpath(ap_alias: &str) -> String {
    format!(
        "Device/WiFi/AccessPoints/AccessPoint[Alias={}]",
        quote_predicate(ap_alias)
    )
}

/// Return the radio xpath for one alias.
fn radio_xpath(radio: &str) -> String {
    format!("Device/WiFi/Radios/Radio[Alias={}]", quote_predicate(radio))
}

/// Append one boolean `setValue` action when the option is present.
fn push_bool_action(actions: &mut Vec<Action>, xpath: &str, value: Option<bool>) {
    if let Some(value) = value {
        actions.push(Action::set_value(xpath, Value::Bool(value)));
    }
}

/// Parse one unsigned integer option.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the text is not a `u32`.
fn parse_uint(raw: &str) -> Result<u32, CliError> {
    raw.trim()
        .parse::<u32>()
        .map_err(|_| CliError::Usage(format!("not an unsigned integer: {raw}")))
}

/// Parse one signed integer option.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the text is not an `i32`.
fn parse_int(raw: &str) -> Result<i32, CliError> {
    raw.trim()
        .parse::<i32>()
        .map_err(|_| CliError::Usage(format!("not an integer: {raw}")))
}

/// Append one unsigned-integer `setValue` action when the option is present.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the text is not a `u32`.
fn push_uint_action(
    actions: &mut Vec<Action>,
    xpath: &str,
    raw: Option<&str>,
) -> Result<(), CliError> {
    if let Some(raw) = raw {
        actions.push(Action::set_value(xpath, Value::from(parse_uint(raw)?)));
    }
    Ok(())
}

/// Map one extension-channel option to its wire value.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the value is not `auto`, `above` or `below`.
fn extension_channel_value(raw: &str) -> Result<&'static str, CliError> {
    let lower = raw.to_ascii_lowercase();
    EXTENSION_CHANNELS
        .iter()
        .copied()
        .find(|(name, _)| *name == lower.as_str())
        .map(|(_, wire)| wire)
        .ok_or_else(|| CliError::Usage(format!("invalid extension channel: {raw}")))
}

/// Map one guard-interval option to its wire value.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the value is not a guard-interval enum.
fn guard_interval_value(raw: &str) -> Result<&'static str, CliError> {
    let upper = raw.to_ascii_uppercase();
    GUARD_INTERVALS
        .iter()
        .copied()
        .find(|value| *value == upper.as_str())
        .ok_or_else(|| CliError::Usage(format!("invalid guard interval: {raw}")))
}

/// Map one preamble option to its wire value.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the value is not `short`, `long` or `auto`.
fn preamble_value(raw: &str) -> Result<&'static str, CliError> {
    let upper = raw.to_ascii_uppercase();
    PREAMBLE_TYPES
        .iter()
        .copied()
        .find(|value| *value == upper.as_str())
        .ok_or_else(|| CliError::Usage(format!("invalid preamble type: {raw}")))
}

/// Map one MAC-filtering mode option to its wire value.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the value is not a MAC-filtering mode.
fn mac_filter_mode(raw: &str) -> Result<&'static str, CliError> {
    let upper = raw.to_ascii_uppercase();
    MAC_FILTER_MODES
        .iter()
        .copied()
        .find(|mode| *mode == upper.as_str())
        .ok_or_else(|| CliError::Usage(format!("invalid MAC filter mode: {raw}")))
}

/// Normalize one MAC address to lower-case colon form.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the text is not a six-octet MAC address.
fn normalize_mac(raw: &str) -> Result<String, CliError> {
    let trimmed = raw.trim();
    if !mac_like(trimmed) {
        return Err(CliError::Usage(format!("not a MAC address: {raw}")));
    }
    Ok(trimmed.to_ascii_lowercase().replace('-', ":"))
}

/// Build the `wifi radio-set` actions (`cli.py:798-812`).
///
/// # Errors
///
/// Return [`CliError::Usage`] when `--channel` is neither `auto` nor an
/// integer, or a new option fails validation.
fn radio_set_actions(radio: &str, options: &WifiRadioSetOptions) -> Result<Vec<Action>, CliError> {
    let xpath = radio_xpath(radio);
    let mut actions = radio_basic_actions(&xpath, options)?;
    actions.extend(radio_advanced_head_actions(&xpath, options)?);
    actions.extend(radio_advanced_tail_actions(&xpath, options)?);
    Ok(actions)
}

/// Build the oracle radio-set actions (`cli.py:798-812`).
///
/// # Errors
///
/// Return [`CliError::Usage`] when `--channel` is neither `auto` nor an
/// integer.
fn radio_basic_actions(
    xpath: &str,
    options: &WifiRadioSetOptions,
) -> Result<Vec<Action>, CliError> {
    let mut actions = Vec::new();
    if let Some(channel) = options.channel.as_deref() {
        if channel.to_lowercase() == "auto" {
            actions.push(Action::set_value(
                &format!("{xpath}/AutoChannelEnable"),
                Value::Bool(true),
            ));
        } else {
            actions.push(Action::set_value(
                &format!("{xpath}/AutoChannelEnable"),
                Value::Bool(false),
            ));
            actions.push(Action::set_value(
                &format!("{xpath}/Channel"),
                parse_value(channel, ValueKind::Int)?,
            ));
        }
    }
    if let Some(bandwidth) = options.bandwidth.as_deref() {
        actions.push(Action::set_value(
            &format!("{xpath}/OperatingChannelBandwidth"),
            Value::String(bandwidth.to_uppercase()),
        ));
    }
    push_bool_action(&mut actions, &format!("{xpath}/Enable"), options.enable);
    if let Some(power) = options.power {
        actions.push(Action::set_value(
            &format!("{xpath}/TransmitPower"),
            Value::from(power),
        ));
    }
    Ok(actions)
}

/// Build the leading advanced radio-set actions.
///
/// # Errors
///
/// Return [`CliError::Usage`] when a numeric or enum option is invalid.
fn radio_advanced_head_actions(
    xpath: &str,
    options: &WifiRadioSetOptions,
) -> Result<Vec<Action>, CliError> {
    let mut actions = Vec::new();
    push_uint_action(
        &mut actions,
        &format!("{xpath}/AutoChannelRefreshPeriod"),
        options.auto_channel_refresh.as_deref(),
    )?;
    if let Some(raw) = options.extension_channel.as_deref() {
        actions.push(Action::set_value(
            &format!("{xpath}/ExtensionChannel"),
            Value::String(extension_channel_value(raw)?.to_owned()),
        ));
    }
    if let Some(raw) = options.guard_interval.as_deref() {
        actions.push(Action::set_value(
            &format!("{xpath}/GuardInterval"),
            Value::String(guard_interval_value(raw)?.to_owned()),
        ));
    }
    push_uint_action(
        &mut actions,
        &format!("{xpath}/BeaconPeriod"),
        options.beacon_period.as_deref(),
    )?;
    push_uint_action(
        &mut actions,
        &format!("{xpath}/DTIMPeriod"),
        options.dtim_period.as_deref(),
    )?;
    Ok(actions)
}

/// Build the trailing advanced radio-set actions.
///
/// # Errors
///
/// Return [`CliError::Usage`] when a numeric or enum option is invalid.
fn radio_advanced_tail_actions(
    xpath: &str,
    options: &WifiRadioSetOptions,
) -> Result<Vec<Action>, CliError> {
    let mut actions = Vec::new();
    push_uint_action(
        &mut actions,
        &format!("{xpath}/FragmentationThreshold"),
        options.frag_threshold.as_deref(),
    )?;
    push_uint_action(
        &mut actions,
        &format!("{xpath}/RTSThreshold"),
        options.rts_threshold.as_deref(),
    )?;
    push_uint_action(
        &mut actions,
        &format!("{xpath}/RetryLimit"),
        options.retry_limit.as_deref(),
    )?;
    push_uint_action(
        &mut actions,
        &format!("{xpath}/LongRetryLimit"),
        options.long_retry_limit.as_deref(),
    )?;
    if let Some(raw) = options.preamble.as_deref() {
        actions.push(Action::set_value(
            &format!("{xpath}/PreambleType"),
            Value::String(preamble_value(raw)?.to_owned()),
        ));
    }
    push_bool_action(
        &mut actions,
        &format!("{xpath}/PacketAggregationEnable"),
        options.packet_aggregation,
    );
    if let Some(raw) = options.mcs.as_deref() {
        actions.push(Action::set_value(
            &format!("{xpath}/MCS"),
            Value::from(parse_int(raw)?),
        ));
    }
    Ok(actions)
}

/// Project the band-steering wire object into the CLI row.
fn band_steering_row(steering: &Value) -> Value {
    let root = steering.as_object();
    let bsd = field(root, "BsdParameters").and_then(Value::as_object);
    let bounce = field(bsd, "BounceDetection").and_then(Value::as_object);
    json!({
        "enable": field_value(root, "Enable"),
        "status": field_value(root, "Status"),
        "bsd_scheme": field_value(bsd, "BsdScheme"),
        "bss_transition": field_value(bsd, "BSSTransition"),
        "legacy_band_steering": field_value(bsd, "LegacyBandSteering"),
        "bounce_detection": {
            "window_time": field_value(bounce, "WindowTime"),
            "counts": field_value(bounce, "Counts"),
            "dwell_time": field_value(bounce, "DwellTime"),
        },
        "phy_rate": field_value(bsd, "PhyRate"),
        "airtime_slowest_link": field_value(bsd, "AirtimeSlowestLink"),
        "message_level_debug": field_value(bsd, "MessageLevelDebug"),
    })
}

/// Build the `wifi steering set` actions in flag order.
///
/// # Errors
///
/// Return [`CliError::Usage`] when a numeric option is not a `u32`.
fn band_steering_set_actions(options: &WifiSteeringOptions) -> Result<Vec<Action>, CliError> {
    let mut actions = Vec::new();
    let bsd = format!("{BAND_STEERING_XPATH}/BsdParameters");
    push_bool_action(
        &mut actions,
        &format!("{BAND_STEERING_XPATH}/Enable"),
        options.enable,
    );
    actions.extend(band_steering_bsd_actions(&bsd, options)?);
    actions.extend(band_steering_rate_actions(&bsd, options)?);
    Ok(actions)
}

/// Build the BSD and bounce-detection actions of `wifi steering set`.
///
/// # Errors
///
/// Return [`CliError::Usage`] when a numeric option is not a `u32`.
fn band_steering_bsd_actions(
    bsd: &str,
    options: &WifiSteeringOptions,
) -> Result<Vec<Action>, CliError> {
    let mut actions = Vec::new();
    push_uint_action(
        &mut actions,
        &format!("{bsd}/BsdScheme"),
        options.bsd_scheme.as_deref(),
    )?;
    push_bool_action(
        &mut actions,
        &format!("{bsd}/BSSTransition"),
        options.bss_transition,
    );
    push_bool_action(
        &mut actions,
        &format!("{bsd}/LegacyBandSteering"),
        options.legacy_band_steering,
    );
    let bounce = format!("{bsd}/BounceDetection");
    push_uint_action(
        &mut actions,
        &format!("{bounce}/WindowTime"),
        options.bounce_window.as_deref(),
    )?;
    push_uint_action(
        &mut actions,
        &format!("{bounce}/Counts"),
        options.bounce_counts.as_deref(),
    )?;
    push_uint_action(
        &mut actions,
        &format!("{bounce}/DwellTime"),
        options.bounce_dwell.as_deref(),
    )?;
    Ok(actions)
}

/// Build the rate and debug actions of `wifi steering set`.
///
/// # Errors
///
/// Return [`CliError::Usage`] when a numeric option is not a `u32`.
fn band_steering_rate_actions(
    bsd: &str,
    options: &WifiSteeringOptions,
) -> Result<Vec<Action>, CliError> {
    let mut actions = Vec::new();
    push_uint_action(
        &mut actions,
        &format!("{bsd}/PhyRate"),
        options.phy_rate.as_deref(),
    )?;
    push_uint_action(
        &mut actions,
        &format!("{bsd}/AirtimeSlowestLink"),
        options.slowest_link_airtime.as_deref(),
    )?;
    push_bool_action(
        &mut actions,
        &format!("{bsd}/MessageLevelDebug"),
        options.debug,
    );
    Ok(actions)
}

/// Project the MAC-filtering fields of one access-point wire object.
fn mac_filter_row(ap: &Value) -> Value {
    let filtering = ap
        .as_object()
        .and_then(|object| object.get("MACFiltering"))
        .and_then(Value::as_object);
    let addresses = field(filtering, "MACAddresses")
        .filter(|value| value.is_array())
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    json!({
        "mode": field_value(filtering, "Mode"),
        "mac_addresses": addresses,
    })
}

/// Return the current MAC address list of one access-point wire object.
fn mac_filter_current_addresses(ap: &Value) -> Vec<String> {
    let filtering = ap
        .as_object()
        .and_then(|object| object.get("MACFiltering"))
        .and_then(Value::as_object);
    list(field(filtering, "MACAddresses"))
        .into_iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// Apply the MAC-filtering list options to the current list.
///
/// # Errors
///
/// Return [`CliError::Usage`] when an added or removed MAC is invalid.
fn mac_filter_apply(
    current: &[String],
    options: &MacFilterOptions,
) -> Result<Vec<String>, CliError> {
    let mut addresses: Vec<String> = if options.clear {
        Vec::new()
    } else {
        current.iter().map(|mac| mac_norm(mac)).collect()
    };
    for raw in &options.add {
        let mac = normalize_mac(raw)?;
        if !addresses.contains(&mac) {
            addresses.push(mac);
        }
    }
    for raw in &options.remove {
        let mac = normalize_mac(raw)?;
        addresses.retain(|existing| existing != &mac);
    }
    Ok(addresses)
}

/// Build the `wifi mac-filter set` actions in mode-then-list order.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the mode or a MAC address is invalid.
fn mac_filter_actions(
    ap_alias: &str,
    current: &[String],
    options: &MacFilterOptions,
) -> Result<Vec<Action>, CliError> {
    let xpath = ap_xpath(ap_alias);
    let mut actions = Vec::new();
    if let Some(mode) = &options.mode {
        actions.push(Action::set_value(
            &format!("{xpath}/MACFiltering/Mode"),
            Value::String(mac_filter_mode(mode)?.to_owned()),
        ));
    }
    if options.has_list_change() {
        let addresses = mac_filter_apply(current, options)?;
        actions.push(Action::set_value(
            &format!("{xpath}/MACFiltering/MACAddresses"),
            Value::Array(addresses.into_iter().map(Value::String).collect()),
        ));
    }
    Ok(actions)
}

/// Project the advanced radio wire object into the CLI row.
fn radio_advanced_row(radio: &Value) -> Value {
    let radio = radio.as_object();
    json!({
        "auto_channel_refresh_period": field_value(radio, "AutoChannelRefreshPeriod"),
        "extension_channel": field_value(radio, "ExtensionChannel"),
        "guard_interval": field_value(radio, "GuardInterval"),
        "beacon_period": field_value(radio, "BeaconPeriod"),
        "dtim_period": field_value(radio, "DTIMPeriod"),
        "fragmentation_threshold": field_value(radio, "FragmentationThreshold"),
        "rts_threshold": field_value(radio, "RTSThreshold"),
        "retry_limit": field_value(radio, "RetryLimit"),
        "long_retry_limit": field_value(radio, "LongRetryLimit"),
        "preamble_type": field_value(radio, "PreambleType"),
        "packet_aggregation_enable": field_value(radio, "PacketAggregationEnable"),
        "mcs": field_value(radio, "MCS"),
    })
}

/// Build the `firewall set` actions in option order.
fn firewall_set_actions(options: &FirewallSetOptions) -> Vec<Action> {
    let mut actions = Vec::new();
    if let Some(value) = options.port_scan_detection {
        actions.push(Action::set_value(
            "Device/Firewall/PortScanDetection",
            Value::Bool(value),
        ));
    }
    if let Some(value) = options.block_fragmented {
        actions.push(Action::set_value(
            "Device/Firewall/BlockFragmentedIPPackets",
            Value::Bool(value),
        ));
    }
    actions
}

/// Build the `time set` actions in a fixed leaf order.
///
/// # Errors
///
/// Return [`CliError::Usage`] when a server pair or number is invalid, or when
/// the sync interval is not a `u32`.
fn time_set_actions(options: &TimeSetOptions) -> Result<Vec<Action>, CliError> {
    let mut actions = Vec::new();
    push_bool_action(
        &mut actions,
        &format!("{TIME_XPATH}/Enable"),
        options.enable,
    );
    actions.extend(ntp_server_actions(&options.servers)?);
    if let Some(timezone) = options.timezone.as_deref() {
        actions.push(Action::set_value(
            &format!("{TIME_XPATH}/LocalTimeZone"),
            Value::String(timezone.to_owned()),
        ));
    }
    push_uint_action(
        &mut actions,
        &format!("{TIME_XPATH}/NTPSyncInterval"),
        options.sync_interval.as_deref(),
    )?;
    Ok(actions)
}

/// Build the `NTPServer<N>` actions sorted by server number.
///
/// # Errors
///
/// Return [`CliError::Usage`] when a pair is incomplete, the number is outside
/// 1 to 5, the host is empty or a number repeats.
fn ntp_server_actions(pairs: &[String]) -> Result<Vec<Action>, CliError> {
    let mut servers = BTreeMap::new();
    let (chunks, remainder) = pairs.as_chunks::<2>();
    for [number, host] in chunks {
        let number = parse_ntp_server_number(number)?;
        let host = host.trim();
        if host.is_empty() {
            return Err(CliError::Usage(format!(
                "NTP server {number} host is empty"
            )));
        }
        if servers.insert(number, host.to_owned()).is_some() {
            return Err(CliError::Usage(format!(
                "duplicate NTP server number: {number}"
            )));
        }
    }
    if !remainder.is_empty() {
        return Err(CliError::Usage("--server requires N HOST".to_owned()));
    }
    Ok(servers
        .into_iter()
        .map(|(number, host)| {
            Action::set_value(
                &format!("{TIME_XPATH}/NTPServer{number}"),
                Value::String(host),
            )
        })
        .collect())
}

/// Parse one NTP server number and check the 1 to 5 range.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the text is not a `u32` or is out of range.
fn parse_ntp_server_number(raw: &str) -> Result<u32, CliError> {
    let number = parse_uint(raw)?;
    if !(NTP_SERVER_MIN..=NTP_SERVER_MAX).contains(&number) {
        return Err(CliError::Usage(format!(
            "NTP server number must be {NTP_SERVER_MIN} to {NTP_SERVER_MAX}: {raw}"
        )));
    }
    Ok(number)
}

/// Build the `dns set` actions in a fixed leaf order.
///
/// # Errors
///
/// Return [`CliError::Usage`] when a cache size or forwarder value is invalid.
fn dns_set_actions(options: &DnsSetOptions) -> Result<Vec<Action>, CliError> {
    let mut actions = Vec::new();
    push_bool_action(
        &mut actions,
        &format!("{DNS_XPATH}/Relay/Enable"),
        options.relay_enable,
    );
    push_bool_action(
        &mut actions,
        &format!("{DNS_XPATH}/Client/Enable"),
        options.client_enable,
    );
    push_uint_action(
        &mut actions,
        &format!("{DNS_XPATH}/Relay/CacheSize"),
        options.cache_size.as_deref(),
    )?;
    actions.extend(dns_forwarding_set_actions(options)?);
    actions.extend(dns_forward_remove_action(options)?);
    Ok(actions)
}

/// Build the `DNSServer` and `Enable` actions of one forwarding entry.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the uid or server is empty or too long.
fn dns_forwarding_set_actions(options: &DnsSetOptions) -> Result<Vec<Action>, CliError> {
    let mut actions = Vec::new();
    if options.forward_server.is_none() && options.forward_enable.is_none() {
        return Ok(actions);
    }
    let Some(uid) = options.forward_uid.as_deref() else {
        return Err(CliError::Usage(
            "--forward-uid is required for forwarder changes".to_owned(),
        ));
    };
    let uid = uid.trim();
    if uid.is_empty() {
        return Err(CliError::Usage("forward uid is empty".to_owned()));
    }
    let xpath = dns_forwarding_xpath(uid);
    if let Some(server) = options.forward_server.as_deref() {
        let server = forward_server_value(server)?;
        actions.push(Action::set_value(
            &format!("{xpath}/DNSServer"),
            Value::String(server.to_owned()),
        ));
    }
    if let Some(enable) = options.forward_enable {
        actions.push(Action::set_value(
            &format!("{xpath}/Enable"),
            Value::Bool(enable),
        ));
    }
    Ok(actions)
}

/// Build the `deleteChild` action of `--forward-remove`.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the uid is empty.
fn dns_forward_remove_action(options: &DnsSetOptions) -> Result<Vec<Action>, CliError> {
    let Some(uid) = options.forward_remove.as_deref() else {
        return Ok(Vec::new());
    };
    let uid = uid.trim();
    if uid.is_empty() {
        return Err(CliError::Usage("forward remove uid is empty".to_owned()));
    }
    Ok(vec![Action::delete_child(&dns_forwarding_xpath(uid))])
}

/// Return the xpath of one forwarding entry.
fn dns_forwarding_xpath(uid: &str) -> String {
    format!("{DNS_FORWARDINGS_XPATH}[@uid={}]", quote_predicate(uid))
}

/// Validate one forwarding server value and return its trimmed text.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the text is empty or longer than 45
/// characters.
fn forward_server_value(raw: &str) -> Result<&str, CliError> {
    let server = raw.trim();
    if server.is_empty() {
        return Err(CliError::Usage("forwarding server is empty".to_owned()));
    }
    if server.chars().count() > FORWARD_SERVER_MAX_LEN {
        return Err(CliError::Usage(format!(
            "forwarding server is longer than {FORWARD_SERVER_MAX_LEN} characters"
        )));
    }
    Ok(server)
}

/// Build the `dhcp set` actions in the oracle's order (`cli.py:1096-1108`).
fn dhcp_set_actions(options: &DhcpSetOptions) -> Vec<Action> {
    let mut actions = Vec::new();
    if let Some(enable) = options.enable {
        actions.push(Action::set_value(DHCP_ENABLE_XPATH, Value::Bool(enable)));
    }
    if let Some(start) = &options.start {
        actions.push(Action::set_value(
            &format!("{POOL_XPATH}/MinAddress"),
            Value::String(start.clone()),
        ));
    }
    if let Some(end) = &options.end {
        actions.push(Action::set_value(
            &format!("{POOL_XPATH}/MaxAddress"),
            Value::String(end.clone()),
        ));
    }
    if let Some(lease) = options.lease_time {
        actions.push(Action::set_value(
            &format!("{POOL_XPATH}/LeaseTime"),
            Value::from(lease),
        ));
    }
    if let Some(dns) = &options.dns {
        actions.push(Action::set_value(
            &format!("{POOL_XPATH}/DNSServers"),
            Value::String(dns.clone()),
        ));
    }
    if let Some(domain) = &options.domain {
        actions.push(Action::set_value(
            &format!("{POOL_XPATH}/DomainName"),
            Value::String(domain.clone()),
        ));
    }
    actions
}

/// Build the `ddns set` actions in the oracle's order (`cli.py:1387-1399`).
fn ddns_set_actions(options: &DdnsSetOptions) -> Vec<Action> {
    let mut actions = Vec::new();
    if let Some(service) = &options.service {
        actions.push(Action::set_value(
            &format!("{DDNS_CLIENT_XPATH}/ServiceReference"),
            Value::String(format!(
                "Device/Services/DynamicDNS/Services/Service[Name='{service}']"
            )),
        ));
    }
    if let Some(username) = &options.username {
        actions.push(Action::set_value(
            &format!("{DDNS_CLIENT_XPATH}/Username"),
            Value::String(username.clone()),
        ));
    }
    if let Some(password) = &options.password {
        actions.push(Action::set_value(
            &format!("{DDNS_CLIENT_XPATH}/Password"),
            Value::String(password.clone()),
        ));
    }
    if let Some(hostname) = &options.hostname {
        actions.push(Action::set_value(
            &format!("{DDNS_CLIENT_XPATH}/Hostnames/Hostname[@uid=\"1\"]/Name"),
            Value::String(hostname.clone()),
        ));
    }
    if let Some(enable) = options.enable {
        actions.push(Action::set_value(
            &format!("{DDNS_CLIENT_XPATH}/Enable"),
            Value::Bool(enable),
        ));
    }
    actions
}

/// Return the static-address list xpath (`cli.py:1031`).
fn static_addresses_xpath() -> String {
    format!("{POOL_XPATH}/StaticAddresses")
}

/// Find one reservation by alias, IP or normalized MAC (`cli.py:1073-1074`).
fn find_reservation<'a>(ident: &str, addresses: &'a Value) -> Option<&'a Value> {
    let wanted = mac_norm(ident);
    list(Some(addresses)).into_iter().find(|address| {
        let alias = address.get("Alias").and_then(Value::as_str);
        let ip = address.get("Yiaddr").and_then(Value::as_str);
        let mac = address.get("Chaddr").and_then(Value::as_str);
        alias == Some(ident) || ip == Some(ident) || mac.is_some_and(|mac| mac_norm(mac) == wanted)
    })
}

/// Build the delete xpath of one reservation (`cli.py:1076`).
fn reservation_xpath(alias: &str) -> String {
    format!(
        "{POOL_XPATH}/StaticAddresses/StaticAddress[Alias={}]",
        quote_predicate(alias)
    )
}

/// Return the uid of one firewall interface row (`cli.py:1327-1330`).
///
/// # Errors
///
/// Return [`CliError::NotFound`] when no interface matches, or
/// [`ApiError::Protocol`] when the row carries no uid.
fn firewall_interface_uid(interfaces: &Value, iface: &str) -> Result<i64, CliError> {
    let found = list(Some(interfaces))
        .into_iter()
        .find(|row| reference_tail(row.get("Interface").unwrap_or(&Value::Null)) == iface);
    let Some(row) = found else {
        return Err(CliError::NotFound {
            what: "firewall interface".to_owned(),
            ident: iface.to_owned(),
        });
    };
    row.get("uid").and_then(Value::as_i64).ok_or_else(|| {
        CliError::Api(ApiError::Protocol(
            "firewall interface has no uid".to_owned(),
        ))
    })
}

/// Build the `firewall ping` action for one interface (`cli.py:1331-1334`).
fn firewall_ping_action(uid: i64, state_on: bool, v6: bool) -> Action {
    let key = if v6 {
        "RespondToPing6"
    } else {
        "RespondToPing4"
    };
    Action::set_value(
        &format!("Device/Firewall/Interfaces/Interface[@uid=\"{uid}\"]/{key}"),
        Value::Bool(state_on),
    )
}

/// Return the `@uid` xpath of one interface alias (`cli.py:1500-1501`).
fn interface_uid_xpath(iface: &str) -> String {
    format!(
        "Device/IP/Interfaces/Interface[Alias={}]/@uid",
        quote_predicate(iface)
    )
}

/// Return the diagnostics interface reference (`cli.py:1501`).
fn interface_reference(value: &Value) -> String {
    format!("Device.IP.Interface.{}", python_str(Some(value)))
}

/// Build the `ping` parameters (`cli.py:1522-1527`).
fn diag_ping_parameters(host: &str, count: i64, interface: &str) -> Value {
    json!({
        "Host": host,
        "Count": count,
        "Protocol": "AUTO",
        "Interface": interface,
    })
}

/// Build the `traceRoute` parameters (`cli.py:1546-1552`).
fn diag_traceroute_parameters(host: &str, count: i64, interface: &str) -> Value {
    json!({
        "Host": host,
        "Protocol": "AUTO",
        "Count": count,
        "Interface": interface,
    })
}

/// Build one diagnostics RPC action (`cli.py:1517-1529,1542-1554`).
fn diag_rpc_action(method: &str, probe: &DiagProbe, interface: &str) -> Action {
    let parameters = if method == "ping" {
        diag_ping_parameters(&probe.host, probe.count, interface)
    } else {
        diag_traceroute_parameters(&probe.host, probe.count, interface)
    };
    Action::rpc(Some("Device"), method, Some(parameters))
}

/// Build the `addChild` action of one reservation (`cli.py:1055-1062`).
fn reserve_action(mac: &str, ip: &str) -> Action {
    Action::add_child(
        &static_addresses_xpath(),
        json!({"StaticAddress": {"Enable": true, "Yiaddr": ip, "Chaddr": mac}}),
        None,
    )
}

/// Build the two `dmz set` actions (`cli.py:1264`).
fn dmz_set_actions(ip: Value) -> Vec<Action> {
    vec![
        Action::set_value(&format!("{DMZ_XPATH}/InternalClient"), ip),
        Action::set_value(&format!("{DMZ_XPATH}/Enable"), Value::Bool(true)),
    ]
}

/// Build the `dmz off` action (`cli.py:1272`).
fn dmz_off_actions() -> Vec<Action> {
    vec![Action::set_value(
        &format!("{DMZ_XPATH}/Enable"),
        Value::Bool(false),
    )]
}

/// Build the `upnp on` actions (`cli.py:1430`).
fn upnp_on_actions() -> Vec<Action> {
    vec![
        Action::set_value("Device/UPnP/Device/Enable", Value::Bool(true)),
        Action::set_value("Device/UPnP/Device/UPnPIGD", Value::Bool(true)),
    ]
}

/// Build the `upnp off` actions (`cli.py:1438-1440`).
fn upnp_off_actions() -> Vec<Action> {
    vec![
        Action::set_value("Device/UPnP/Device/UPnPIGD", Value::Bool(false)),
        Action::set_value("Device/UPnP/Device/Enable", Value::Bool(false)),
    ]
}

/// Build the `portfw enable` or `portfw disable` actions (`cli.py:1221-1231`).
fn portfw_uid_actions(uids: &[i64], enabled: bool) -> Vec<Action> {
    uids.iter()
        .map(|uid| {
            Action::set_value(
                &format!("{PORT_MAPPINGS_XPATH}/PortMapping[@uid=\"{uid}\"]/Enable"),
                Value::Bool(enabled),
            )
        })
        .collect()
}

/// Read the host table and return the typed hosts.
///
/// # Errors
///
/// Return the read or protocol error.
async fn read_hosts(session: &mut Session) -> Result<Vec<Device>, CliError> {
    let raw = session.read_hosts_wire().await?;
    wire_hosts(&raw)
}

/// Run `host rename IDENT NAME` (`cli.py:630-638`).
///
/// # Errors
///
/// Return the client-build, login, read, resolve, write or pipeline error.
pub(crate) async fn run_host_rename(
    context: &RunContext<'_>,
    ident: &str,
    name: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let hosts = read_hosts(&mut session).await?;
    let uid = host_uid(resolve_host(ident, &hosts)?)?;
    let xpath = format!(r#"Device/Hosts/Hosts/Host[@uid="{uid}"]/UserFriendlyName"#);
    let actions = vec![Action::set_value(&xpath, Value::String(name.to_owned()))];
    session
        .write_with(
            context,
            actions,
            WriteGate::from_context(context, "host rename"),
        )
        .await
}

/// Run `host set-type IDENT TYPE` (`cli.py:641-649`).
///
/// # Errors
///
/// Return the client-build, login, read, resolve, write or pipeline error.
pub(crate) async fn run_host_set_type(
    context: &RunContext<'_>,
    ident: &str,
    device_type: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let hosts = read_hosts(&mut session).await?;
    let uid = host_uid(resolve_host(ident, &hosts)?)?;
    let xpath = format!(r#"Device/Hosts/Hosts/Host[@uid="{uid}"]/UserDeviceType"#);
    let actions = vec![Action::set_value(
        &xpath,
        Value::String(device_type.to_owned()),
    )];
    session
        .write_with(
            context,
            actions,
            WriteGate::from_context(context, "host set-type"),
        )
        .await
}

/// Run `host forget IDENT` (`cli.py:652-660`).
///
/// # Errors
///
/// Return the confirmation, client-build, login, read, resolve, write or
/// pipeline error.
pub(crate) async fn run_host_forget(
    context: &RunContext<'_>,
    ident: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let hosts = read_hosts(&mut session).await?;
    let uid = host_uid(resolve_host(ident, &hosts)?)?;
    let actions = vec![Action::delete_child(&format!(
        r#"Device/Hosts/Hosts/Host[@uid="{uid}"]"#
    ))];
    session
        .write_with(
            context,
            actions,
            WriteGate::from_context(context, "host forget"),
        )
        .await
}

/// Resolve one host identifier to its uid.
///
/// # Errors
///
/// Return the read, not-found or protocol error.
async fn resolve_host_uid(session: &mut Session, ident: &str) -> Result<i64, CliError> {
    let hosts = read_hosts(session).await?;
    host_uid(resolve_host(ident, &hosts)?)
}

/// Run `host block IDENT --hours N`.
///
/// Write `UnblockHoursCount = N` for the resolved host; the command makes no
/// behavioral claim beyond the leaf name.
///
/// # Errors
///
/// Return the usage, client-build, login, read, resolve, write or pipeline
/// error.
pub(crate) async fn run_host_block(
    context: &RunContext<'_>,
    ident: &str,
    hours: &str,
) -> Result<RunOutput, CliError> {
    let hours = parse_uint(hours)?;
    let mut session = Session::open(context).await?;
    let uid = resolve_host_uid(&mut session, ident).await?;
    let action = host_leaf_action(uid, "UnblockHoursCount", Value::from(hours));
    session
        .write_with(
            context,
            vec![action],
            WriteGate::from_context(context, "host block"),
        )
        .await
}

/// Run `host unblock IDENT`.
///
/// Write `UnblockHoursCount = 0` for the resolved host.
///
/// # Errors
///
/// Return the client-build, login, read, resolve, write or pipeline error.
pub(crate) async fn run_host_unblock(
    context: &RunContext<'_>,
    ident: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let uid = resolve_host_uid(&mut session, ident).await?;
    let action = host_leaf_action(uid, "UnblockHoursCount", Value::from(0));
    session
        .write_with(
            context,
            vec![action],
            WriteGate::from_context(context, "host unblock"),
        )
        .await
}

/// Run `host hide IDENT`.
///
/// Write `Hidden = true` for the resolved host.
///
/// # Errors
///
/// Return the client-build, login, read, resolve, write or pipeline error.
pub(crate) async fn run_host_hide(
    context: &RunContext<'_>,
    ident: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let uid = resolve_host_uid(&mut session, ident).await?;
    let action = host_leaf_action(uid, "Hidden", Value::Bool(true));
    session
        .write_with(
            context,
            vec![action],
            WriteGate::from_context(context, "host hide"),
        )
        .await
}

/// Run `host unhide IDENT`.
///
/// Write `Hidden = false` for the resolved host.
///
/// # Errors
///
/// Return the client-build, login, read, resolve, write or pipeline error.
pub(crate) async fn run_host_unhide(
    context: &RunContext<'_>,
    ident: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let uid = resolve_host_uid(&mut session, ident).await?;
    let action = host_leaf_action(uid, "Hidden", Value::Bool(false));
    session
        .write_with(
            context,
            vec![action],
            WriteGate::from_context(context, "host unhide"),
        )
        .await
}

/// Run `wifi steering set [OPTIONS]`.
///
/// # Errors
///
/// Return the usage, client-build, login, write or pipeline error.
pub(crate) async fn run_wifi_steering_set(
    context: &RunContext<'_>,
    options: &WifiSteeringOptions,
) -> Result<RunOutput, CliError> {
    let actions = band_steering_set_actions(options)?;
    if actions.is_empty() {
        return Err(nothing_to_change());
    }
    Session::write(
        context,
        actions,
        WriteGate::from_context(context, "wifi steering set"),
    )
    .await
}

/// Run `wifi mac-filter set AP [OPTIONS]`.
///
/// # Errors
///
/// Return the usage, client-build, login, read, resolve, write or pipeline
/// error.
pub(crate) async fn run_wifi_mac_filter_set(
    context: &RunContext<'_>,
    ident: &str,
    options: &MacFilterOptions,
) -> Result<RunOutput, CliError> {
    if options.is_empty() {
        return Err(nothing_to_change());
    }
    let mut session = Session::open(context).await?;
    let ap = resolve_ap_alias(&mut session, ident).await?;
    let wire = session.read_wire_one(&ap_xpath(&ap)).await?;
    let current = mac_filter_current_addresses(&wire);
    let actions = mac_filter_actions(&ap, &current, options)?;
    session
        .write_with(
            context,
            actions,
            WriteGate::from_context(context, "wifi mac-filter set"),
        )
        .await
}

/// Run `wifi set IDENT [OPTIONS]` (`cli.py:729-762`).
///
/// # Errors
///
/// Return the usage, client-build, login, read, resolve, write or pipeline
/// error.
pub(crate) async fn run_wifi_set(
    context: &RunContext<'_>,
    ident: &str,
    options: &WifiSetOptions,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let rows = wifi_rows(&wifi_read(&mut session).await?);
    let row = resolve_wifi(ident, &rows)?;
    let alias = wifi_identity(&row, "alias", "alias")?;
    let ap = wifi_identity(&row, "ap", "access-point alias")?;
    let actions = wifi_set_actions(alias, ap, options);
    if actions.is_empty() {
        return Err(nothing_to_change());
    }
    session
        .write_with(
            context,
            actions,
            WriteGate::from_context(context, "wifi set"),
        )
        .await
}

/// Run `wifi radio-set RADIO [OPTIONS]` (`cli.py:788-813`).
///
/// # Errors
///
/// Return the usage, client-build, login, write or pipeline error.
pub(crate) async fn run_wifi_radio_set(
    context: &RunContext<'_>,
    radio: &str,
    options: &WifiRadioSetOptions,
) -> Result<RunOutput, CliError> {
    let actions = radio_set_actions(radio, options)?;
    if actions.is_empty() {
        return Err(nothing_to_change());
    }
    Session::write(
        context,
        actions,
        WriteGate::from_context(context, "wifi radio-set"),
    )
    .await
}

/// Run `wifi wps IDENT` (`cli.py:851-858`).
///
/// # Errors
///
/// Return the client-build, login, read, resolve, write or pipeline error.
pub(crate) async fn run_wifi_wps(
    context: &RunContext<'_>,
    ident: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let rows = wifi_rows(&wifi_read(&mut session).await?);
    let row = resolve_wifi(ident, &rows)?;
    let ap = wifi_identity(&row, "ap", "access-point alias")?;
    let xpath = format!(
        "Device/WiFi/AccessPoints/AccessPoint[Alias={}]",
        quote_predicate(ap)
    );
    let actions = vec![Action::rpc(
        Some(xpath.as_str()),
        "startWPS",
        Some(json!({})),
    )];
    session
        .write_with(
            context,
            actions,
            WriteGate::from_context(context, "startWPS"),
        )
        .await
}

/// Run `wifi scan [RADIO]` (`cli.py:861-867`).
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_wifi_scan(
    context: &RunContext<'_>,
    radio: &str,
) -> Result<RunOutput, CliError> {
    let action = Action::rpc(Some("Device"), "scanWifi", Some(json!({"Radio": radio})));
    Session::write(
        context,
        vec![action],
        WriteGate::from_context(context, "scanWifi"),
    )
    .await
}

/// Run `dhcp reserve MAC IP` (`cli.py:1046-1063`).
///
/// # Errors
///
/// Return the client-build, login, read, resolve, write or pipeline error.
pub(crate) async fn run_dhcp_reserve(
    context: &RunContext<'_>,
    mac: &str,
    ip: &str,
) -> Result<RunOutput, CliError> {
    if !mac_like(mac) {
        let mut session = Session::open(context).await?;
        let hosts = read_hosts(&mut session).await?;
        let host = resolve_host(mac, &hosts)?;
        let resolved = mac_for_reservation(host_phys_address(host)?);
        let actions = vec![reserve_action(&resolved, ip)];
        return session
            .write_with(
                context,
                actions,
                WriteGate::from_context(context, "dhcp reserve"),
            )
            .await;
    }
    let actions = vec![reserve_action(&mac_for_reservation(mac), ip)];
    Session::write(
        context,
        actions,
        WriteGate::from_context(context, "dhcp reserve"),
    )
    .await
}

/// Run `dhcp unreserve IDENT` (`cli.py:1066-1082`).
///
/// # Errors
///
/// Return the confirmation, client-build, login, read, resolve, write or
/// pipeline error.
pub(crate) async fn run_dhcp_unreserve(
    context: &RunContext<'_>,
    ident: &str,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let addresses = session.read_wire_one(&static_addresses_xpath()).await?;
    let Some(reservation) = find_reservation(ident, &addresses) else {
        return Err(CliError::NotFound {
            what: "reservation".to_owned(),
            ident: ident.to_owned(),
        });
    };
    let alias = reservation
        .get("Alias")
        .and_then(Value::as_str)
        .filter(|alias| !alias.is_empty())
        .ok_or_else(|| CliError::Api(ApiError::Protocol("reservation has no alias".to_owned())))?;
    let actions = vec![Action::delete_child(&reservation_xpath(alias))];
    session
        .write_with(
            context,
            actions,
            WriteGate::from_context(context, "dhcp unreserve"),
        )
        .await
}

/// Run `dhcp set [OPTIONS]` (`cli.py:1085-1110`).
///
/// # Errors
///
/// Return the usage, client-build, login, write or pipeline error.
pub(crate) async fn run_dhcp_set(
    context: &RunContext<'_>,
    options: &DhcpSetOptions,
) -> Result<RunOutput, CliError> {
    let actions = dhcp_set_actions(options);
    if actions.is_empty() {
        return Err(nothing_to_change());
    }
    Session::write(
        context,
        actions,
        WriteGate::from_context(context, "dhcp set"),
    )
    .await
}

/// Run `portfw add [OPTIONS]` (`cli.py:1166-1199`).
///
/// # Errors
///
/// Return the usage, client-build, login, read, resolve, write or pipeline
/// error.
pub(crate) async fn run_portfw_add(
    context: &RunContext<'_>,
    options: &PortfwAddOptions,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let ip = if is_ipv4_literal(&options.ip) {
        options.ip.clone()
    } else {
        let hosts = read_hosts(&mut session).await?;
        host_ipv4(resolve_host(&options.ip, &hosts)?)?.to_owned()
    };
    let mappings = session.read_wire_one(PORT_MAPPINGS_XPATH).await?;
    let rule = portfw_rule(&ip, options, &mappings)?;
    let actions = vec![Action::add_child(
        PORT_MAPPINGS_XPATH,
        json!({"PortMapping": rule}),
        None,
    )];
    session
        .write_with(
            context,
            actions,
            WriteGate::from_context(context, "portfw add"),
        )
        .await
}

/// Run `portfw rm UID...` (`cli.py:1206-1213`).
///
/// # Errors
///
/// Return the confirmation, client-build, login, write or pipeline error.
pub(crate) async fn run_portfw_rm(
    context: &RunContext<'_>,
    uids: &[i64],
) -> Result<RunOutput, CliError> {
    let actions = uids
        .iter()
        .map(|uid| {
            Action::delete_child(&format!(
                "{PORT_MAPPINGS_XPATH}/PortMapping[@uid=\"{uid}\"]"
            ))
        })
        .collect();
    Session::write(
        context,
        actions,
        WriteGate::from_context(context, "portfw rm"),
    )
    .await
}

/// Run `portfw enable UID...` (`cli.py:1216-1222`).
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_portfw_enable(
    context: &RunContext<'_>,
    uids: &[i64],
) -> Result<RunOutput, CliError> {
    Session::write(
        context,
        portfw_uid_actions(uids, true),
        WriteGate::from_context(context, "portfw enable"),
    )
    .await
}

/// Run `portfw disable UID...` (`cli.py:1225-1231`).
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_portfw_disable(
    context: &RunContext<'_>,
    uids: &[i64],
) -> Result<RunOutput, CliError> {
    Session::write(
        context,
        portfw_uid_actions(uids, false),
        WriteGate::from_context(context, "portfw disable"),
    )
    .await
}

/// Run `dmz set TARGET` (`cli.py:1257-1264`).
///
/// # Errors
///
/// Return the client-build, login, read, resolve, write or pipeline error.
pub(crate) async fn run_dmz_set(
    context: &RunContext<'_>,
    target: &str,
) -> Result<RunOutput, CliError> {
    if is_ipv4_literal(target) {
        let actions = dmz_set_actions(Value::String(target.to_owned()));
        return Session::write(
            context,
            actions,
            WriteGate::from_context(context, "dmz set"),
        )
        .await;
    }
    let mut session = Session::open(context).await?;
    let hosts = read_hosts(&mut session).await?;
    let host = resolve_host(target, &hosts)?;
    let ip = Value::String(host_ipv4(host)?.to_owned());
    session
        .write_with(
            context,
            dmz_set_actions(ip),
            WriteGate::from_context(context, "dmz set"),
        )
        .await
}

/// Run `dmz off` (`cli.py:1267-1272`).
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_dmz_off(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    Session::write(
        context,
        dmz_off_actions(),
        WriteGate::from_context(context, "dmz off"),
    )
    .await
}

/// Run `firewall level LEVEL` (`cli.py:1307-1316`).
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_firewall_level(
    context: &RunContext<'_>,
    level: &str,
) -> Result<RunOutput, CliError> {
    let action = Action::set_value("Device/Firewall/Config", Value::String(level.to_owned()));
    Session::write(
        context,
        vec![action],
        WriteGate::from_context(context, "firewall level"),
    )
    .await
}

/// Run `firewall ping STATE [--iface] [--v6]` (`cli.py:1319-1334`).
///
/// # Errors
///
/// Return the not-found, client-build, login, read, write or pipeline error.
pub(crate) async fn run_firewall_ping(
    context: &RunContext<'_>,
    options: &FirewallPingOptions,
) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let interfaces = session.read_wire_one(FIREWALL_INTERFACES_XPATH).await?;
    let uid = firewall_interface_uid(&interfaces, &options.iface)?;
    let action = firewall_ping_action(uid, options.state_on, options.v6);
    session
        .write_with(
            context,
            vec![action],
            WriteGate::from_context(context, "firewall ping"),
        )
        .await
}

/// Run `firewall set [OPTIONS]`.
///
/// # Errors
///
/// Return the usage, client-build, login, write or pipeline error.
pub(crate) async fn run_firewall_set(
    context: &RunContext<'_>,
    options: &FirewallSetOptions,
) -> Result<RunOutput, CliError> {
    let actions = firewall_set_actions(options);
    if actions.is_empty() {
        return Err(nothing_to_change());
    }
    Session::write(
        context,
        actions,
        WriteGate::from_context(context, "firewall set"),
    )
    .await
}

/// Run `ddns set [OPTIONS]` (`cli.py:1376-1402`).
///
/// # Errors
///
/// Return the usage, client-build, login, write or pipeline error.
pub(crate) async fn run_ddns_set(
    context: &RunContext<'_>,
    options: &DdnsSetOptions,
) -> Result<RunOutput, CliError> {
    let actions = ddns_set_actions(options);
    if actions.is_empty() {
        return Err(nothing_to_change());
    }
    Session::write(
        context,
        actions,
        WriteGate::from_context(context, "ddns set"),
    )
    .await
}

/// Run `upnp on` (`cli.py:1425-1430`).
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_upnp_on(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    Session::write(
        context,
        upnp_on_actions(),
        WriteGate::from_context(context, "upnp on"),
    )
    .await
}

/// Run `upnp off` (`cli.py:1433-1440`).
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_upnp_off(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    Session::write(
        context,
        upnp_off_actions(),
        WriteGate::from_context(context, "upnp off"),
    )
    .await
}

/// Run one interface-aware diagnostic RPC (`cli.py:1509-1556`).
///
/// A dry run prints the `<IFACE>` placeholder without a read; a live run reads
/// the interface uid first, exactly like the oracle (`cli.py:1526`).
///
/// # Errors
///
/// Return the client-build, login, read, write or pipeline error.
async fn run_diag_interface_rpc(
    context: &RunContext<'_>,
    probe: &DiagProbe,
    method: &str,
) -> Result<RunOutput, CliError> {
    if context.global.dry_run {
        let interface = format!("<{}>", probe.iface);
        let action = diag_rpc_action(method, probe, &interface);
        return Session::write(
            context,
            vec![action],
            WriteGate::from_context(context, method),
        )
        .await;
    }
    let mut session = Session::open(context).await?;
    let uid = session
        .read_wire_one(&interface_uid_xpath(&probe.iface))
        .await?;
    let action = diag_rpc_action(method, probe, &interface_reference(&uid));
    session
        .write_with(
            context,
            vec![action],
            WriteGate::from_context(context, method),
        )
        .await
}

/// Run `diag ping HOST [-c N] [--iface]` (`cli.py:1509-1531`).
///
/// # Errors
///
/// Return the client-build, login, read, write or pipeline error.
pub(crate) async fn run_diag_ping(
    context: &RunContext<'_>,
    probe: &DiagProbe,
) -> Result<RunOutput, CliError> {
    run_diag_interface_rpc(context, probe, "ping").await
}

/// Run `diag traceroute HOST [-c N] [--iface]` (`cli.py:1534-1556`).
///
/// # Errors
///
/// Return the client-build, login, read, write or pipeline error.
pub(crate) async fn run_diag_traceroute(
    context: &RunContext<'_>,
    probe: &DiagProbe,
) -> Result<RunOutput, CliError> {
    run_diag_interface_rpc(context, probe, "traceRoute").await
}

/// Run `diag nslookup HOST` (`cli.py:1559-1565`).
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_diag_nslookup(
    context: &RunContext<'_>,
    host: &str,
) -> Result<RunOutput, CliError> {
    let action = Action::rpc(Some("Device"), "nslookup", Some(json!({"Host": host})));
    Session::write(
        context,
        vec![action],
        WriteGate::from_context(context, "nslookup"),
    )
    .await
}

/// Run `diag arping` (`cli.py:1568-1573`).
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_diag_arping(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let action = Action::rpc(Some("Device"), "arping", Some(json!({})));
    Session::write(
        context,
        vec![action],
        WriteGate::from_context(context, "arping"),
    )
    .await
}

/// Run `diag dhcp-servers` (`cli.py:1576-1581`).
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_diag_dhcp_servers(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let action = Action::rpc(Some("Device"), "DhcpServerList", Some(json!({})));
    Session::write(
        context,
        vec![action],
        WriteGate::from_context(context, "DhcpServerList"),
    )
    .await
}

/// Run `diag speedtest [--servers]` (`cli.py:1594-1601`).
///
/// # Errors
///
/// Return the client-build, login, write or pipeline error.
pub(crate) async fn run_diag_speedtest(
    context: &RunContext<'_>,
    servers: bool,
) -> Result<RunOutput, CliError> {
    let method = if servers {
        "SpeedTestGetServersList"
    } else {
        "speedTestClient"
    };
    let action = Action::rpc(Some(SPEED_TEST_XPATH), method, Some(json!({})));
    Session::write(
        context,
        vec![action],
        WriteGate::from_context(context, method),
    )
    .await
}

impl Session {
    /// Send one write batch, or render its preview or confirmation error.
    ///
    /// The dry-run preview comes before the `--yes` check, because the oracle
    /// previews a destructive action without confirmation (`cli.py:129-140`).
    /// A write that the caller did not confirm never opens a session, so it
    /// sends no HTTP request.
    ///
    /// # Errors
    ///
    /// Return the confirmation, client-build, login, write or pipeline error.
    async fn write(
        context: &RunContext<'_>,
        actions: Vec<Action>,
        gate: WriteGate,
    ) -> Result<RunOutput, CliError> {
        let Some(preview) = write_gate(&actions, &gate)? else {
            let session = Self::open(context).await?;
            return session.send(context, actions).await;
        };
        finish(&preview, Vec::new(), context.options)
    }

    /// Send one write batch on an already open session, or render its preview.
    ///
    /// A leaf that resolves an identifier first reuses its read session here,
    /// so one command sends one login, like the oracle's cached client.
    ///
    /// # Errors
    ///
    /// Return the confirmation, write or pipeline error.
    #[expect(
        clippy::too_many_arguments,
        reason = "the three inputs mirror Session::write plus self"
    )]
    async fn write_with(
        self,
        context: &RunContext<'_>,
        actions: Vec<Action>,
        gate: WriteGate,
    ) -> Result<RunOutput, CliError> {
        let Some(preview) = write_gate(&actions, &gate)? else {
            return self.send(context, actions).await;
        };
        finish(&preview, self.warnings, context.options)
    }

    /// Send one batch and render one row per action (`cli.py:456-462`).
    ///
    /// # Errors
    ///
    /// Return the confirmation, client-build, login, write or pipeline error.
    async fn batch(
        context: &RunContext<'_>,
        actions: Vec<Action>,
        gate: WriteGate,
    ) -> Result<RunOutput, CliError> {
        let Some(preview) = write_gate(&actions, &gate)? else {
            let mut session = Self::open(context).await?;
            let outcomes = session.execute(actions).await?;
            let rows = Value::Array(outcomes.iter().map(outcome_row).collect());
            return session.render(context, &rows);
        };
        finish(&preview, Vec::new(), context.options)
    }

    /// Send one write batch on this session and render the success payload.
    ///
    /// # Errors
    ///
    /// Return the write or pipeline error.
    async fn send(
        mut self,
        context: &RunContext<'_>,
        actions: Vec<Action>,
    ) -> Result<RunOutput, CliError> {
        let outcomes = self.execute(actions).await?;
        let payload = write_payload(&outcomes)?;
        self.render(context, &payload)
    }

    /// Send one write batch and return one outcome per sent action.
    ///
    /// # Errors
    ///
    /// Return the mapped API error; a session error also clears the cache.
    async fn execute(&mut self, actions: Vec<Action>) -> Result<Vec<ActionOutcome>, CliError> {
        match self.client.execute_actions(actions).await {
            Ok(outcomes) => Ok(outcomes),
            Err(error) => Err(self.fail(error)),
        }
    }
}

/// Set the daemon status path (`DESIGN.md` §11.2).
const DAEMON_STATUS_PATH: &str = "/v1/status";
/// Set the daemon configuration path (`DESIGN.md` §11.2).
const DAEMON_CONFIG_PATH: &str = "/v1/config";
/// Set the daemon check path (`DESIGN.md` §11.2).
const DAEMON_CHECK_PATH: &str = "/v1/check";
/// Set the daemon reboot path (`DESIGN.md` §11.2).
const DAEMON_REBOOT_PATH: &str = "/v1/reboot";
/// Set the daemon stop path (`DESIGN.md` §11.2).
const DAEMON_STOP_PATH: &str = "/v1/stop";
/// Set the daemon reload path.
const DAEMON_RELOAD_PATH: &str = "/v1/reload";
/// Set the interval between two stop socket polls.
const STOP_POLL_INTERVAL: Duration = Duration::from_millis(100);
/// Cap the wait for a stopped daemon to unlink its socket.
const STOP_SOCKET_CAP: Duration = Duration::from_secs(5);
/// Warn when a stopped daemon still holds its socket after the cap.
///
/// The stop was accepted, so the CLI exits 0; a daemon that never unlinks is
/// the daemon's bug (`DESIGN.md` §11.2). The message is bare like every other
/// run warning; `main` writes each one verbatim.
const STOP_SOCKET_WARNING: &str =
    "the daemon socket is still present after the stop; the daemon may still be draining";
/// Require explicit confirmation for a daemon reboot (`DESIGN.md` §11.2).
const REBOOT_CONFIRMATION_MESSAGE: &str =
    "daemon reboot is destructive; re-run with --yes (or --dry-run to preview)";

/// Run `daemon status`.
///
/// # Errors
///
/// Return the discovery, transport, response, malformed or pipeline error.
pub(crate) async fn run_daemon_status(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let client = daemon_client(context)?;
    let value = client.get(DAEMON_STATUS_PATH).await?;
    render_daemon_object(value, context)
}

/// Run `daemon config show`.
///
/// # Errors
///
/// Return the discovery, transport, response, malformed or pipeline error.
pub(crate) async fn run_daemon_config_show(
    context: &RunContext<'_>,
) -> Result<RunOutput, CliError> {
    let client = daemon_client(context)?;
    let value = client.get(DAEMON_CONFIG_PATH).await?;
    render_daemon_object(value, context)
}

/// Run `daemon check-now`.
///
/// Send exactly one request. A busy (409) or modem (502) failure is the
/// daemon's typed error and is never retried (`DESIGN.md` §11.2).
///
/// # Errors
///
/// Return the discovery, transport, response, malformed or pipeline error.
pub(crate) async fn run_daemon_check_now(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let client = daemon_client(context)?;
    let value = client.post_empty(DAEMON_CHECK_PATH).await?;
    render_daemon_object(value, context)
}

/// Run `daemon reboot`.
///
/// Print the planned request and send nothing on `--dry-run`. Otherwise,
/// require `--yes` before any socket discovery, then post exactly one
/// `{"confirm":true}` body and render the accepted object (`DESIGN.md` §11.2).
///
/// # Errors
///
/// Return [`CliError::Confirmation`] without `--yes`, then the discovery,
/// transport, response, malformed or pipeline error.
pub(crate) async fn run_daemon_reboot(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    if context.global.dry_run {
        return finish(&daemon_reboot_preview(), Vec::new(), context.options);
    }
    if !context.global.yes {
        return Err(CliError::Confirmation {
            message: REBOOT_CONFIRMATION_MESSAGE.to_owned(),
            actions: None,
        });
    }
    let client = daemon_client(context)?;
    let value = client
        .post_json(DAEMON_REBOOT_PATH, &daemon_reboot_body())
        .await?;
    render_daemon_object(value, context)
}

/// Build the confirmed reboot request body (`DESIGN.md` §11.2).
fn daemon_reboot_body() -> Value {
    json!({"confirm": true})
}

/// Build the `daemon reboot --dry-run` preview (`DESIGN.md` §11.2).
#[must_use]
pub(crate) fn daemon_reboot_preview() -> Value {
    json!({
        "dry_run": true,
        "request": {
            "method": "POST",
            "path": DAEMON_REBOOT_PATH,
            "body": daemon_reboot_body(),
        }
    })
}

/// Run `daemon stop`.
///
/// Render the accepted stop, then wait for the daemon to unlink its socket. A
/// socket that outlives the cap adds one warning, because the stop was
/// accepted and the CLI does not fail it (`DESIGN.md` §11.2).
///
/// # Errors
///
/// Return the discovery, transport, response, malformed or pipeline error.
pub(crate) async fn run_daemon_stop(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let client = daemon_client(context)?;
    let path = client.socket_path().to_path_buf();
    let response = client.post_empty(DAEMON_STOP_PATH).await?;
    let value = require_daemon_object(response)?;
    let output = finish(&value, Vec::new(), context.options)?;
    if wait_for_socket_gone(&path, STOP_SOCKET_CAP).await {
        return Ok(output);
    }
    Ok(RunOutput {
        text: output.text,
        warnings: vec![STOP_SOCKET_WARNING.to_owned()],
        exit_code: 0,
    })
}

/// Wait for one daemon socket path to disappear.
///
/// Poll every [`STOP_POLL_INTERVAL`] until the path is gone or `cap` elapses.
/// Return `true` when the path is gone and `false` at the cap. The sleep is
/// async so the current-thread runtime is never blocked.
pub(crate) async fn wait_for_socket_gone(path: &Path, cap: Duration) -> bool {
    let started = Instant::now();
    loop {
        if !path.exists() {
            return true;
        }
        let remaining = cap.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return false;
        }
        tokio::time::sleep(remaining.min(STOP_POLL_INTERVAL)).await;
    }
}

/// Keep one JSON object or reject any other shape.
fn require_daemon_object(value: Value) -> Result<Value, CliError> {
    if value.is_object() {
        Ok(value)
    } else {
        Err(CliError::Daemon(DaemonError::Malformed))
    }
}

/// Build one daemon client from the loaded configuration.
///
/// The socket path comes from `control.socket_path`; an empty value uses the
/// platform default.
fn daemon_client(context: &RunContext<'_>) -> Result<DaemonClient, CliError> {
    let socket = crate::daemon_client::resolve_socket_path(
        &context.resolved.config.control.socket_path,
        &crate::config::env_var,
    )?;
    Ok(DaemonClient::new(
        socket,
        crate::cli::connection_timeout(&context.resolved.config.connection)?,
    )?)
}

/// Run `daemon reload`.
///
/// Send one empty body. The daemon re-reads the file and answers with the
/// fields that need a restart; every other change applies live. A validation
/// failure keeps the running daemon on its previous configuration.
///
/// # Errors
///
/// Return the discovery, transport, response, malformed or pipeline error.
pub(crate) async fn run_daemon_reload(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let client = daemon_client(context)?;
    let value = client.post_empty(DAEMON_RELOAD_PATH).await?;
    render_daemon_object(value, context)
}

/// Render one daemon JSON object.
fn render_daemon_object(value: Value, context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let value = require_daemon_object(value)?;
    finish(&value, Vec::new(), context.options)
}

pub(crate) mod config;

#[cfg(test)]
mod tests;

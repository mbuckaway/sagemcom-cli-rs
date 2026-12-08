// SPDX-License-Identifier: MIT

//! Implement the flat read leaves: `status`, `info`, `hosts`, `wan`, `fiber`,
//! `lan`, `dns`, `time`, `voice`, `usb` and the read form of `leds`.
//!
//! Each handler opens one cached session, performs the oracle's read(s), then
//! projects the reply into the oracle row shape (`cli.py:515-1493`). A
//! `get_value_by_xpath` value is decamelized by the client, so its inner keys
//! are `snake_case`; a `get_many` value keeps the wire keys and is unwrapped
//! by the client. Every projection mirrors the oracle's row field names; the
//! one recorded rename is `link_up_s` to `last_change_secs`
//! (`REVIEW-FINDINGS.md`, `PARITY.md` §4.2).
//!
//! No command here sends a write action. `leds` registers the read form only;
//! RE8 adds the `on|off` write form.

use sagemcom_api::{ApiError, Client, Device, ReqwestTransport, WanStatus};
use serde_json::{Map, Value, json};

use crate::cache::SessionCache;
use crate::cli::{
    BuiltClient, CliError, RunContext, RunOutput, build_client, clear_cache, clears_cache, finish,
    save_session,
};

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
/// Set the time container xpath (`cli.py:1445`).
const TIME_XPATH: &str = "Device/Time";
/// Set the voice services xpath (`cli.py:1452`).
const VOICE_XPATH: &str = "Device/Services/VoiceServices";
/// Set the USB container xpath (`cli.py:1471`).
const USB_XPATH: &str = "Device/USB";
/// Set the LED power-saving xpath (`cli.py:1481`).
const LED_POWER_SAVING_XPATH: &str = "Device/Managers/Led/LedPowerSaving";
/// Set the LED power-saving mode xpath (`cli.py:1482`).
const LED_MODE_XPATH: &str = "Device/Managers/Led/LedPowerSavingMode";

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
    let info = unwrap_single(session.read_one(DEVICE_INFO_XPATH).await?);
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
    let hosts = match session.client.get_hosts(!all).await {
        Ok(hosts) => hosts,
        Err(error) => return Err(session.fail(error)),
    };
    let row = if raw {
        serde_json::to_value(&hosts).unwrap_or(Value::Null)
    } else {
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
        unwrap_single(session.read_one(WAN_XPATH).await?)
    } else {
        match session.client.get_wan_status().await {
            Ok(wan) => wan_row(&wan),
            Err(error) => return Err(session.fail(error)),
        }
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
    let dns = unwrap_single(session.read_one(DNS_XPATH).await?);
    let row = dns_row(&dns);
    session.render(context, &row)
}

/// Run `time` (`cli.py:1443-1449`).
///
/// # Errors
///
/// Return the client-build, login, read or pipeline error.
pub(crate) async fn run_time(context: &RunContext<'_>) -> Result<RunOutput, CliError> {
    let mut session = Session::open(context).await?;
    let time = unwrap_single(session.read_one(TIME_XPATH).await?);
    let row = Value::Object(scalars(&time));
    session.render(context, &row)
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
    let value = unwrap_single(session.read_one(USB_XPATH).await?);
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
fn unwrap_single(value: Value) -> Value {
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
        info.get("memory_status").cloned().unwrap_or(Value::Null),
    );
    row.insert(
        "CPUUsage".to_owned(),
        info.get("process_status")
            .and_then(|status| status.get("cpu_usage"))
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
        .get("temperature_status")
        .and_then(|status| status.get("temperature_sensors"))
        .and_then(Value::as_array);
    sensors.map_or_else(
        || json!([]),
        |sensors| {
            Value::Array(
                sensors
                    .iter()
                    .map(|sensor| sensor.get("value").cloned().unwrap_or(Value::Null))
                    .collect(),
            )
        },
    )
}

/// Project the process table (`cli.py:580-585`).
fn process_rows(info: &Value) -> Value {
    let processes = info
        .get("process_status")
        .and_then(|status| status.get("processes"))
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
        "Command": field_value(process, "command"),
        "Size": field_value(process, "size"),
        "CPUTime": field_value(process, "cpu_time"),
        "State": field_value(process, "state"),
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
    (0..6).all(|_| octets.next().is_some_and(is_mac_octet)) && octets.next().is_none()
}

/// Return whether one string is a two-digit hexadecimal octet.
fn is_mac_octet(octet: &str) -> bool {
    octet.len() == 2 && octet.bytes().all(|byte| byte.is_ascii_hexdigit())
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
        "last_change_secs": wan.last_change_secs,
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
fn fiber_row(optical: Option<&Value>, g988: Option<&Value>) -> Value {
    let optical = object(optical);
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
    let client = object(dns.get("client"));
    let servers = field(client, "servers")
        .and_then(Value::as_array)
        .map(|servers| servers.iter().map(dns_server_row).collect::<Vec<Value>>())
        .unwrap_or_default();
    let relay = dns.get("relay").map_or_else(Map::new, scalars);
    json!({
        "hostnames": field_value(client, "host_name"),
        "local_domains": field_value(client, "local_domains"),
        "servers": servers,
        "relay": Value::Object(relay),
    })
}

/// Project one DNS server row (`cli.py:1345-1347`).
fn dns_server_row(server: &Value) -> Value {
    let server = server.as_object();
    json!({
        "Alias": field_value(server, "alias"),
        "Enable": field_value(server, "enable"),
        "Status": field_value(server, "status"),
        "DNSServer": field_value(server, "dns_server"),
        "Type": field_value(server, "type"),
    })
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

#[cfg(test)]
mod tests;

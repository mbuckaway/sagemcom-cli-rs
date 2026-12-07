// SPDX-License-Identifier: MIT

//! Model the router's hosts, device information, port mappings and speed-test
//! history, and normalise legacy reply keys with the pinned pyhumps 3.8.0
//! walker.
//!
//! [`Device`] and [`DeviceInfo`] deserialize the walked value with plain
//! `snake_case` field names. Only `SNMP` and `CLID` carry a rename, because
//! the walker leaves those keys unchanged (`models.py:106,110`; spike §5.4).
//! [`decamelize_key`] reproduces `humps.decamelize` and [`decamelize`] applies
//! it to every object key in one legacy action value at any depth
//! (`client.py:228`). The literal outputs are pinned by
//! `docs/spikes/03-pyhumps.md` §3.
//!
//! [`PortMapping`] carries the oracle's 19 fields with `uid` and `enable`
//! required (`models.py:132-167`); it deliberately has no `remote_host`, which
//! the CLI reads from the raw reply (`PARITY.md` §5.6). [`parse_speed_test_history`]
//! splits the oracle's comma-separated history (`client.py:913-926`). It fixes
//! RD-1 by parsing `block_traffic` as an explicit boolean instead of Python's
//! truthy `bool("false")`, and formats the timestamp with
//! [`format_timestamp`]'s explicit UTC offset instead of the host-local
//! `time.localtime` (RD-3; `PARITY.md` §7.1).
//!
//! The `#[cfg(kani)]` harness in `kani.rs` runs in the scheduled verification
//! lane. `.github/workflows/kani.yml` does not exist in the repository yet;
//! RE15 owns that lane.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::errors::ApiError;

#[cfg(kani)]
mod kani;

#[cfg(test)]
mod tests;

/// Represent one host connected to the router (`models.py:11-69`).
///
/// Every field is optional because the oracle's filtering `**kwargs`
/// constructor leaves an absent key unset (`models.py:54-59`). Unknown keys
/// are dropped, so the model deliberately rejects no unknown key.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Device {
    /// Set the host index.
    pub uid: Option<i64>,
    /// Set the display alias.
    pub alias: Option<String>,
    /// Set the physical (MAC) address.
    pub phys_address: Option<String>,
    /// Set the IP address.
    pub ip_address: Option<String>,
    /// Set the address source.
    pub address_source: Option<String>,
    /// Set the DHCP client identifier.
    pub dhcp_client: Option<String>,
    /// Set the remaining lease time in seconds.
    pub lease_time_remaining: Option<i64>,
    /// Set the associated device reference; an `Any` field in the oracle.
    pub associated_device: Option<Value>,
    /// Set the layer-1 interface; an `Any` field in the oracle.
    pub layer1_interface: Option<Value>,
    /// Set the layer-3 interface; an `Any` field in the oracle.
    pub layer3_interface: Option<Value>,
    /// Set the vendor class identifier; an `Any` field in the oracle.
    pub vendor_class_id: Option<Value>,
    /// Set the client identifier; an `Any` field in the oracle.
    pub client_id: Option<Value>,
    /// Set the user class identifier; an `Any` field in the oracle.
    pub user_class_id: Option<Value>,
    /// Set the host name; an `Any` field in the oracle.
    pub host_name: Option<Value>,
    /// Set whether the host is active.
    pub active: Option<bool>,
    /// Set the lease start timestamp.
    pub lease_start: Option<i64>,
    /// Set the lease duration in seconds.
    pub lease_duration: Option<i64>,
    /// Set the interface type.
    pub interface_type: Option<String>,
    /// Set the detected device type.
    pub detected_device_type: Option<String>,
    /// Set the last active-change timestamp; an `Any` field in the oracle.
    pub active_last_change: Option<Value>,
    /// Set the user-friendly name.
    pub user_friendly_name: Option<String>,
    /// Set the user host name.
    pub user_host_name: Option<String>,
    /// Set the user device type; an `Any` field in the oracle.
    pub user_device_type: Option<Value>,
    /// Set the icon reference; an `Any` field in the oracle.
    pub icon: Option<Value>,
    /// Set the room reference; an `Any` field in the oracle.
    pub room: Option<Value>,
    /// Set whether the blacklist is enabled.
    pub blacklist_enable: Option<bool>,
    /// Set whether the host is blacklisted.
    pub blacklisted: Option<bool>,
    /// Set the unblocked hours count.
    pub unblock_hours_count: Option<i64>,
    /// Set the blacklist status.
    pub blacklist_status: Option<bool>,
    /// Set whether the schedule blacklists the host.
    pub blacklisted_according_to_schedule: Option<bool>,
    /// Set the blacklist schedule entries.
    pub blacklisted_schedule: Option<Vec<Value>>,
    /// Set whether the host is hidden.
    pub hidden: Option<bool>,
    /// Set the free-form options.
    pub options: Option<Vec<Value>>,
    /// Set the IPv6 vendor class identifier; an `Any` field in the oracle.
    pub vendor_class_idv6: Option<Value>,
    /// Set the IPv4 addresses.
    pub ipv4_addresses: Option<Vec<Value>>,
    /// Set the IPv6 addresses.
    pub ipv6_addresses: Option<Vec<Value>>,
    /// Set the device-type association; an `Any` field in the oracle.
    pub device_type_association: Option<Value>,
}

impl Device {
    /// Return the unique device identifier: the upper-case physical address.
    ///
    /// The oracle treats an empty address as absent
    /// (`phys_address.upper() if phys_address else None`, `models.py:35-46`),
    /// so an empty string reads as `None`.
    #[must_use]
    pub fn id(&self) -> Option<String> {
        self.phys_address
            .as_ref()
            .filter(|address| !address.is_empty())
            .map(|address| address.to_uppercase())
    }

    /// Return the device name: `user_host_name`, else `host_name`.
    ///
    /// The oracle's `user_host_name or host_name` skips an empty user host name
    /// and treats an empty host name as absent too (`models.py:35-46`).
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.user_host_name
            .as_deref()
            .filter(|name| !name.is_empty())
            .or_else(|| {
                self.host_name
                    .as_ref()
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
            })
    }
}

/// Represent the router's device information (`models.py:74-127`).
///
/// Every field is optional at the model because the oracle's filtering
/// `**kwargs` constructor leaves an absent key unset (`models.py:117-121`).
/// The legacy fallback read enforces `mac_address` after construction, so the
/// model itself accepts its absence.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// Set the MAC address.
    pub mac_address: Option<String>,
    /// Set the serial number.
    pub serial_number: Option<String>,
    /// Set the manufacturer; an `Any` field in the oracle.
    pub manufacturer: Option<Value>,
    /// Set the model name; an `Any` field in the oracle.
    pub model_name: Option<Value>,
    /// Set the model number; an `Any` field in the oracle.
    pub model_number: Option<Value>,
    /// Set the software version.
    pub software_version: Option<String>,
    /// Set the hardware version.
    pub hardware_version: Option<String>,
    /// Set the bootloader version; an `Any` field in the oracle.
    pub bootloader_version: Option<Value>,
    /// Set the device category; an `Any` field in the oracle.
    pub device_category: Option<Value>,
    /// Set the manufacturer OUI; an `Any` field in the oracle.
    pub manufacturer_oui: Option<Value>,
    /// Set the product class.
    pub product_class: Option<String>,
    /// Set the description.
    pub description: Option<String>,
    /// Set the additional hardware version.
    pub additional_hardware_version: Option<String>,
    /// Set the additional software version.
    pub additional_software_version: Option<String>,
    /// Set the external firmware version.
    pub external_firmware_version: Option<String>,
    /// Set the internal firmware version.
    pub internal_firmware_version: Option<String>,
    /// Set the GUI firmware version.
    pub gui_firmware_version: Option<String>,
    /// Set the GUI API version.
    ///
    /// The oracle declares a float but stores the wire leaf verbatim, and the
    /// fixture carries a string (`"1.23"` in `device_info.json`), so the value
    /// is kept as-is (`models.py:94,117-121`).
    pub guiapi_version: Option<Value>,
    /// Set the provisioning code.
    pub provisioning_code: Option<String>,
    /// Set the uptime in seconds.
    pub up_time: Option<i64>,
    /// Set the first-use date.
    pub first_use_date: Option<String>,
    /// Set the mode.
    pub mode: Option<String>,
    /// Set the country.
    pub country: Option<String>,
    /// Set the reboot count.
    pub reboot_count: Option<i64>,
    /// Set the nodes to restore.
    pub nodes_to_restore: Option<String>,
    /// Set the router name.
    pub router_name: Option<String>,
    /// Set the reboot status.
    pub reboot_status: Option<f64>,
    /// Set the reset status.
    pub reset_status: Option<f64>,
    /// Set the update status.
    pub update_status: Option<f64>,
    /// Set the SNMP flag; the walker leaves the wire key `SNMP`.
    #[serde(rename = "SNMP")]
    pub snmp: Option<bool>,
    /// Set the first-connection flag.
    pub first_connection: Option<bool>,
    /// Set the build date.
    pub build_date: Option<String>,
    /// Set the specification version.
    pub spec_version: Option<String>,
    /// Set the client identifier; the walker leaves the wire key `CLID`.
    #[serde(rename = "CLID")]
    pub clid: Option<String>,
    /// Set the flush-device-log flag.
    pub flush_device_log: Option<bool>,
    /// Set the locations.
    ///
    /// The oracle declares a string but stores the wire leaf verbatim, and the
    /// fixture carries an array (empty in `device_info.json`), so the value is
    /// kept as-is (`models.py:112,117-121`).
    pub locations: Option<Value>,
    /// Set the API version.
    pub api_version: Option<String>,
}

impl DeviceInfo {
    /// Return the unique gateway identifier: the MAC address.
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        self.mac_address.as_deref()
    }
}

/// Represent one port-mapping entry (`models.py:132-167`).
///
/// `uid` and `enable` are required; every other field follows the oracle's
/// `T | None` annotation and is optional. Unknown keys are dropped, like the
/// oracle's filtering `**kwargs` constructor. The model deliberately carries
/// no `remote_host`: the oracle does not declare it, and the CLI reads it from
/// the raw reply (`PARITY.md` §5.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortMapping {
    /// Set the mapping identifier; required.
    pub uid: i64,
    /// Set whether the mapping is enabled; required.
    pub enable: bool,
    /// Set the mapping status.
    pub status: Option<String>,
    /// Set the display alias.
    pub alias: Option<String>,
    /// Set the external interface name.
    pub external_interface: Option<String>,
    /// Set whether the mapping applies to every external interface.
    pub all_external_interfaces: Option<bool>,
    /// Set the lease duration in seconds.
    pub lease_duration: Option<i64>,
    /// Set the external port.
    pub external_port: Option<i64>,
    /// Set the end of the external port range.
    pub external_port_end_range: Option<i64>,
    /// Set the internal interface name.
    pub internal_interface: Option<String>,
    /// Set the internal port.
    pub internal_port: Option<i64>,
    /// Set the transport protocol.
    pub protocol: Option<String>,
    /// Set the service name.
    pub service: Option<String>,
    /// Set the internal client address.
    pub internal_client: Option<String>,
    /// Set the public IP address.
    pub public_ip: Option<String>,
    /// Set the description.
    pub description: Option<String>,
    /// Set the creator.
    pub creator: Option<String>,
    /// Set the mapping target.
    pub target: Option<String>,
    /// Set the lease start timestamp.
    pub lease_start: Option<String>,
}

/// Represent one speed-test history row (`models.py:171-190`).
///
/// Every field is required because the history columns align one-to-one
/// (`client.py:913-926`). `parse_speed_test_history` builds the rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeedTestResult {
    /// Set the rendered timestamp, `%Y-%m-%d %H:%M:%S` at an explicit offset.
    pub timestamp: String,
    /// Set the selected server address.
    pub selected_server_address: String,
    /// Set whether traffic was blocked during the test.
    pub block_traffic: bool,
    /// Set the latency reading.
    pub latency: String,
    /// Set the upload rate.
    pub upload: f64,
    /// Set the download rate.
    pub download: f64,
}

/// Represent the status of the WAN `IP_DATA` interface (`cli.py:880-917`).
///
/// The leaf set is closed by the secondary oracle (`cli.py:892-916`) and the
/// live `IP_DATA` capture (`docs/captures/live-read-20261206T160458.txt:34`).
/// The wire names are the post-decamelize names, so `IfcName` becomes
/// `ifc_name`, `LastChange` becomes `last_change`, and `IPv4Addresses` becomes
/// `i_pv4_addresses`. Unknown leaves are dropped and every optional leaf stays
/// `None` when absent; no default is invented (`DESIGN.md` §5.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WanStatus {
    /// Set the interface status; required (`Status`).
    pub status: String,
    /// Set the logical interface name (`IfcName`).
    #[serde(rename = "ifc_name")]
    pub ifname: Option<String>,
    /// Set the seconds since the last status change (`LastChange`).
    #[serde(rename = "last_change")]
    pub last_change_secs: Option<i64>,
    /// Set the IPv4 addresses (`IPv4Addresses`).
    #[serde(rename = "i_pv4_addresses", default)]
    pub ipv4: Vec<WanIpv4Address>,
    /// Set the IPv6 addresses (`IPv6Addresses`).
    #[serde(rename = "i_pv6_addresses", default)]
    pub ipv6: Vec<WanIpv6Address>,
    /// Set the IPv6 prefixes (`IPv6Prefixes`).
    #[serde(rename = "i_pv6_prefixes", default)]
    pub ipv6_prefixes: Vec<WanIpv6Prefix>,
    /// Set the traffic counters (`Stats`).
    #[serde(default)]
    pub stats: WanStats,
}

/// Represent one IPv4 address on the WAN interface (`cli.py:895-901`).
///
/// Every leaf is optional; an absent or unknown leaf stays `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WanIpv4Address {
    /// Set the IP address (`IPAddress`).
    pub ip_address: Option<String>,
    /// Set the subnet mask (`SubnetMask`).
    pub subnet_mask: Option<String>,
    /// Set the gateway address (`IPGateway`).
    pub ip_gateway: Option<String>,
    /// Set the comma-separated DNS servers (`Dns`).
    pub dns: Option<String>,
    /// Set the addressing type (`AddressingType`).
    pub addressing_type: Option<String>,
    /// Set the address status (`Status`).
    pub status: Option<String>,
}

/// Represent one IPv6 address on the WAN interface (`cli.py:902-906`).
///
/// Every leaf is optional; an absent or unknown leaf stays `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WanIpv6Address {
    /// Set the IP address (`IPAddress`).
    pub ip_address: Option<String>,
    /// Set the address origin (`Origin`).
    pub origin: Option<String>,
    /// Set the address status (`IPAddressStatus`).
    pub ip_address_status: Option<String>,
}

/// Represent one IPv6 prefix on the WAN interface (`cli.py:907-912`).
///
/// Every leaf is optional; an absent or unknown leaf stays `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WanIpv6Prefix {
    /// Set the prefix (`Prefix`).
    pub prefix: Option<String>,
    /// Set the prefix origin (`Origin`).
    pub origin: Option<String>,
    /// Set the prefix status (`PrefixStatus`).
    pub prefix_status: Option<String>,
}

/// Represent the six projected WAN traffic counters (`cli.py:913-916`).
///
/// The live capture mixes JSON strings and integers for the counters, so each
/// value is kept as a [`Value`]. The other `Stats` keys are dropped, matching
/// the oracle's six-key projection.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WanStats {
    /// Set the sent bytes (`BytesSent`).
    pub bytes_sent: Option<Value>,
    /// Set the received bytes (`BytesReceived`).
    pub bytes_received: Option<Value>,
    /// Set the sent error count (`ErrorsSent`).
    pub errors_sent: Option<Value>,
    /// Set the received error count (`ErrorsReceived`).
    pub errors_received: Option<Value>,
    /// Set the sent discard count (`DiscardPacketsSent`).
    pub discard_packets_sent: Option<Value>,
    /// Set the received discard count (`DiscardPacketsReceived`).
    pub discard_packets_received: Option<Value>,
}

/// Format a Unix epoch with an explicit offset as `%Y-%m-%d %H:%M:%S`.
///
/// This replaces the oracle's `time.localtime` rendering (RD-3): the caller
/// supplies the offset in seconds, so the result never depends on the host
/// timezone. The civil-date conversion is Howard Hinnant's `civil_from_days`.
#[must_use]
pub(crate) fn format_timestamp(epoch: i64, offset_secs: i64) -> String {
    let shifted = epoch.saturating_add(offset_secs);
    let days = shifted.div_euclid(SECONDS_PER_DAY);
    let seconds = shifted.rem_euclid(SECONDS_PER_DAY);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds / SECONDS_PER_HOUR;
    let minute = seconds % SECONDS_PER_HOUR / SECONDS_PER_MINUTE;
    let second = seconds % SECONDS_PER_MINUTE;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// Set the seconds in one day.
const SECONDS_PER_DAY: i64 = 86_400;
/// Set the seconds in one hour.
const SECONDS_PER_HOUR: i64 = 3_600;
/// Set the seconds in one minute.
const SECONDS_PER_MINUTE: i64 = 60;

/// Convert days since 1970-01-01 to a proleptic Gregorian civil date.
///
/// This is Howard Hinnant's `civil_from_days`, with Euclidean division so a
/// pre-epoch day still lands on the correct date.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

/// Parse the oracle's textual boolean (`models.py:184`).
///
/// RD-1: the oracle applies `bool(value)` to a string, so `"false"` becomes
/// `True`. The target accepts only `true`/`false`, case-insensitively, and
/// reports every other spelling as a protocol error.
pub(crate) fn parse_bool(value: &str) -> Result<bool, ApiError> {
    if value.eq_ignore_ascii_case("true") {
        return Ok(true);
    }
    if value.eq_ignore_ascii_case("false") {
        return Ok(false);
    }
    Err(ApiError::Protocol(format!("invalid boolean: {value}")))
}

/// Parse the router's comma-separated speed-test history (`client.py:913-926`).
///
/// A null or empty-object history carries no rows. Each column is split on
/// `,`; unequal column lengths, a missing column and an unparseable number are
/// protocol errors. Timestamps render at offset zero (UTC) per RD-3.
pub(crate) fn parse_speed_test_history(history: &Value) -> Result<Vec<SpeedTestResult>, ApiError> {
    let Value::Object(object) = history else {
        if history.is_null() {
            return Ok(Vec::new());
        }
        return Err(ApiError::Protocol(
            "speed test history is not an object".to_owned(),
        ));
    };
    if object.is_empty() {
        return Ok(Vec::new());
    }
    history_rows(&history_columns(object)?)
}

/// Hold the six speed-test history columns after the length check.
struct HistoryColumns<'a> {
    /// Set the epoch column.
    timestamps: Vec<&'a str>,
    /// Set the selected-server-address column.
    addresses: Vec<&'a str>,
    /// Set the block-traffic column.
    blocks: Vec<&'a str>,
    /// Set the latency column.
    latencies: Vec<&'a str>,
    /// Set the upload column.
    uploads: Vec<&'a str>,
    /// Set the download column.
    downloads: Vec<&'a str>,
}

/// Split the six history columns and reject unequal lengths.
fn history_columns(object: &Map<String, Value>) -> Result<HistoryColumns<'_>, ApiError> {
    let columns = HistoryColumns {
        timestamps: history_column(object, "timestamp")?.split(',').collect(),
        addresses: history_column(object, "selected_server_address")?
            .split(',')
            .collect(),
        blocks: history_column(object, "block_traffic")?
            .split(',')
            .collect(),
        latencies: history_column(object, "latency")?.split(',').collect(),
        uploads: history_column(object, "upload")?.split(',').collect(),
        downloads: history_column(object, "download")?.split(',').collect(),
    };
    let lengths = [
        columns.addresses.len(),
        columns.blocks.len(),
        columns.latencies.len(),
        columns.uploads.len(),
        columns.downloads.len(),
    ];
    if lengths
        .iter()
        .any(|&length| length != columns.timestamps.len())
    {
        return Err(ApiError::Protocol(format!(
            "speed test history columns differ in length: {} timestamps",
            columns.timestamps.len()
        )));
    }
    Ok(columns)
}

/// Build one speed-test row per aligned column position.
fn history_rows(columns: &HistoryColumns<'_>) -> Result<Vec<SpeedTestResult>, ApiError> {
    let rows = columns
        .timestamps
        .iter()
        .zip(&columns.addresses)
        .zip(&columns.blocks)
        .zip(&columns.latencies)
        .zip(&columns.uploads)
        .zip(&columns.downloads);
    let mut results = Vec::with_capacity(columns.timestamps.len());
    for (((((timestamp, address), block), latency), upload), download) in rows {
        let epoch = timestamp.parse::<i64>().map_err(|error| {
            ApiError::Protocol(format!(
                "invalid speed test timestamp {timestamp:?}: {error}"
            ))
        })?;
        results.push(SpeedTestResult {
            timestamp: format_timestamp(epoch, 0),
            selected_server_address: (*address).to_owned(),
            block_traffic: parse_bool(block)?,
            latency: (*latency).to_owned(),
            upload: upload.parse::<f64>().map_err(|error| {
                ApiError::Protocol(format!("invalid speed test upload {upload:?}: {error}"))
            })?,
            download: download.parse::<f64>().map_err(|error| {
                ApiError::Protocol(format!("invalid speed test download {download:?}: {error}"))
            })?,
        });
    }
    Ok(results)
}

/// Return one comma-separated history column, or a protocol error.
fn history_column<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, ApiError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::Protocol(format!("speed test history has no string {key:?}")))
}

/// Convert one legacy wire key to the `snake_case` name pyhumps 3.8.0 produces.
///
/// The steps match the vendored `humps.main.decamelize`: strip whitespace,
/// return an all-uppercase or all-numeric key unchanged, fix each acronym run,
/// then separate words and lower-case the result.
#[must_use]
pub(crate) fn decamelize_key(key: &str) -> String {
    let cleaned: String = key
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    if is_upper(&cleaned) || is_numeric(&cleaned) {
        return key.to_owned();
    }
    separate_words(&fix_abbreviations(&cleaned)).to_lowercase()
}

/// Rename every object key in one legacy value, at every depth.
///
/// Object maps are rebuilt in order. When two wire keys rename to one name,
/// the later value wins at the earlier position, matching a Python dict
/// comprehension. Arrays recurse into each element; scalar values are
/// untouched.
pub(crate) fn decamelize(value: &mut Value) {
    match value {
        Value::Object(object) => {
            let entries = std::mem::take(object);
            let mut renamed = Map::with_capacity(entries.len());
            for (key, mut child) in entries {
                decamelize(&mut child);
                renamed.insert(decamelize_key(&key), child);
            }
            *object = renamed;
        }
        Value::Array(items) => {
            for item in items {
                decamelize(item);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// Return whether Python's `str.isupper` holds for the stripped key.
///
/// At least one cased character must exist and no character may be lowercase.
fn is_upper(text: &str) -> bool {
    let mut has_cased = false;
    for character in text.chars() {
        if character.is_lowercase() {
            return false;
        }
        if character.is_uppercase() {
            has_cased = true;
        }
    }
    has_cased
}

/// Return whether Python's `str.isnumeric` holds for the stripped key.
fn is_numeric(text: &str) -> bool {
    !text.is_empty() && text.chars().all(char::is_numeric)
}

/// Rewrite each acronym run the way `_fix_abbreviations` does.
///
/// The pinned class is `[A-Z\d]`. Modem keys are ASCII, so this walker tests
/// the ASCII spellings of the uppercase letter and the digit.
fn fix_abbreviations(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut output = String::with_capacity(text.len());
    let mut index = 0;
    while index < characters.len() {
        let Some(&character) = characters.get(index) else {
            break;
        };
        if !is_acronym_char(character) {
            output.push(character);
            index += 1;
            continue;
        }
        let run_start = index;
        while characters
            .get(index)
            .is_some_and(|&character| is_acronym_char(character))
        {
            index += 1;
        }
        let run_end = index;
        // The greedy run fails the lookahead when a non-acronym character
        // follows. The regex then backtracks to all but the run's last
        // character, whose own lookahead succeeds because it is an acronym
        // character. A one-character run has nothing to backtrack to.
        let matched_end = if run_end == characters.len() {
            run_end
        } else if run_end - run_start > 1 {
            run_end - 1
        } else {
            run_start
        };
        if matched_end > run_start {
            if let Some(run) = characters.get(run_start..matched_end) {
                output.push_str(&title_case(run));
            }
            index = matched_end;
        } else if let Some(run) = characters.get(run_start..run_end) {
            output.extend(run);
        }
    }
    output
}

/// Return whether one character belongs to the pinned `[A-Z\d]` class.
fn is_acronym_char(character: char) -> bool {
    character.is_ascii_uppercase() || character.is_ascii_digit()
}

/// Title-case one acronym run the way Python's `str.title` does.
///
/// A cased character that follows an uncased character becomes upper-case;
/// every other cased character becomes lower-case. A digit is uncased.
fn title_case(run: &[char]) -> String {
    let mut output = String::with_capacity(run.len());
    let mut previous_is_cased = false;
    for &character in run {
        if character.is_ascii_alphabetic() {
            if previous_is_cased {
                output.push(character.to_ascii_lowercase());
            } else {
                output.push(character.to_ascii_uppercase());
            }
            previous_is_cased = true;
        } else {
            output.push(character);
            previous_is_cased = false;
        }
    }
    output
}

/// Join the words of `_separate_words` with one underscore.
///
/// The pinned separator pattern is `[\-_]*[A-Z][^A-Z]*[\-_]*`. The trailing
/// separator run is always empty after the greedy `[^A-Z]*`, so a word is the
/// separators before one ASCII uppercase letter plus every following
/// non-uppercase character.
fn separate_words(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut pieces: Vec<String> = Vec::new();
    let mut cursor = 0;
    let mut search = 0;
    while search < characters.len() {
        let Some(end) = match_word(&characters, search) else {
            search += 1;
            continue;
        };
        if let Some(before) = characters.get(cursor..search) {
            push_non_empty(&mut pieces, before);
        }
        if let Some(word) = characters.get(search..end) {
            push_non_empty(&mut pieces, word);
        }
        cursor = end;
        search = end;
    }
    if let Some(tail) = characters.get(cursor..) {
        push_non_empty(&mut pieces, tail);
    }
    pieces.join("_")
}

/// Match one word of the pinned separator pattern at `start`.
fn match_word(characters: &[char], start: usize) -> Option<usize> {
    let mut index = start;
    while characters
        .get(index)
        .is_some_and(|&character| is_separator(character))
    {
        index += 1;
    }
    let character = *characters.get(index)?;
    if !character.is_ascii_uppercase() {
        return None;
    }
    index += 1;
    while characters
        .get(index)
        .is_some_and(|&character| !character.is_ascii_uppercase())
    {
        index += 1;
    }
    Some(index)
}

/// Return whether one character is a pinned word separator.
fn is_separator(character: char) -> bool {
    character == '-' || character == '_'
}

/// Append a non-empty piece to the split list.
fn push_non_empty(pieces: &mut Vec<String>, characters: &[char]) {
    if !characters.is_empty() {
        pieces.push(characters.iter().collect());
    }
}

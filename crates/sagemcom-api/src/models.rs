// SPDX-License-Identifier: MIT

//! Model the router's hosts and device information, and normalise legacy reply
//! keys with the pinned pyhumps 3.8.0 walker.
//!
//! [`Device`] and [`DeviceInfo`] deserialize the walked value with plain
//! `snake_case` field names. Only `SNMP` and `CLID` carry a rename, because
//! the walker leaves those keys unchanged (`models.py:106,110`; spike §5.4).
//! [`decamelize_key`] reproduces `humps.decamelize` and [`decamelize`] applies
//! it to every object key in one legacy action value at any depth
//! (`client.py:228`). The literal outputs are pinned by
//! `docs/spikes/03-pyhumps.md` §3.
//!
//! The `#[cfg(kani)]` harness in `kani.rs` runs in the scheduled verification
//! lane. `.github/workflows/kani.yml` does not exist in the repository yet;
//! RE15 owns that lane.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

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
    #[must_use]
    pub fn id(&self) -> Option<String> {
        self.phys_address
            .as_ref()
            .map(|address| address.to_uppercase())
    }

    /// Return the device name: `user_host_name`, else `host_name`.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.user_host_name
            .as_deref()
            .or_else(|| self.host_name.as_ref().and_then(Value::as_str))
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

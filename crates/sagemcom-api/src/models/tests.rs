// SPDX-License-Identifier: MIT

//! Unit tests for the pinned pyhumps decamelize walker.

use std::path::Path;

use serde_json::{Map, Value, json};

use super::{Device, DeviceInfo, decamelize, decamelize_key};

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/python-sagemcom-api")
        .join(name);
    let bytes = std::fs::read(&path).expect("fixture is readable");
    serde_json::from_slice(&bytes).expect("fixture is JSON")
}

fn assert_no_camel_keys(value: &Value) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                assert_eq!(
                    decamelize_key(key),
                    key.as_str(),
                    "key {key:?} is not snake_case"
                );
                assert!(
                    !key.chars().any(|character| character.is_ascii_uppercase()),
                    "key {key:?} still carries an uppercase letter"
                );
                assert_no_camel_keys(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                assert_no_camel_keys(item);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

#[test]
fn decamelize_key_table() {
    // Arrange — the literal pyhumps 3.8.0 output pinned by RT03
    // (`docs/spikes/03-pyhumps.md` §3).
    let table = [
        ("UP", "UP"),
        ("SNMP", "SNMP"),
        ("CLID", "CLID"),
        ("GUIFirmwareVersion", "gui_firmware_version"),
        ("GUIAPIVersion", "guiapi_version"),
        ("CamelCase", "camel_case"),
        ("DeviceInfo", "device_info"),
        ("Uid", "uid"),
        ("APIVersion", "api_version"),
        ("MACAddress", "mac_address"),
        ("IPAddress", "ip_address"),
        ("IPv4Addresses", "i_pv4_addresses"),
        ("IPv6Addresses", "i_pv6_addresses"),
        ("VendorClassIDv6", "vendor_class_i_dv6"),
        ("ipv4_addresses", "ipv4_addresses"),
    ];

    // Act and Assert
    for (input, expected) in table {
        assert_eq!(decamelize_key(input), expected, "input {input:?}");
    }
    let snake = decamelize_key("ipv4_addresses");
    assert_eq!(decamelize_key(&snake), "ipv4_addresses");
}

#[test]
fn decamelize_property_never_panics_or_empties() {
    // Arrange — ASCII, mixed case, separators and non-ASCII text. Calling the
    // walker asserts that it does not panic.
    let inputs = [
        "",
        "a",
        "A",
        "A1",
        "aB",
        "__",
        "a_b-c",
        "ÜberAlles",
        "naïveCamel",
        "日本語",
        "ΑΒΓ",
        "  A B  ",
        "x y z",
        "é",
        "ß",
        "ǅ",
    ];

    // Act and Assert
    for input in inputs {
        let output = decamelize_key(input);
        if !input.is_empty() {
            assert!(!output.is_empty(), "input {input:?} produced an empty key");
        }
    }
}

#[test]
fn decamelize_walks_objects_and_lists() {
    // Arrange — a nested object and list; scalar values must not change.
    let mut value = json!({
        "DeviceInfo": {
            "MACAddress": "AA",
            "IPv4Addresses": ["10.0.0.1", "LiteralCamel"],
            "UpTime": 5
        },
        "Hosts": [
            {"HostName": "router", "Blacklisted": false},
            7,
            "KeepMe"
        ],
        "already_snake": {"keep_me": true}
    });

    // Act
    decamelize(&mut value);

    // Assert — keys are renamed at every depth; values, including strings,
    // lists and numbers, are untouched.
    assert_eq!(
        value,
        json!({
            "device_info": {
                "mac_address": "AA",
                "i_pv4_addresses": ["10.0.0.1", "LiteralCamel"],
                "up_time": 5
            },
            "hosts": [
                {"host_name": "router", "blacklisted": false},
                7,
                "KeepMe"
            ],
            "already_snake": {"keep_me": true}
        })
    );
}

#[test]
fn decamelize_object_keeps_the_last_duplicate() {
    // Arrange — two wire keys that rename to one name. Python's dict
    // comprehension keeps the later value at the earlier position.
    let mut object = Map::new();
    object.insert("Name".to_owned(), json!(1));
    object.insert("name".to_owned(), json!(2));
    let mut value = Value::Object(object);

    // Act
    decamelize(&mut value);

    // Assert
    assert_eq!(value, json!({"name": 2}));
}

/// Set the pyhumps outputs expected at the top level of the first host map.
const HOST_SNAKE_KEYS: [&str; 43] = [
    "uid",
    "alias",
    "phys_address",
    "ip_address",
    "address_source",
    "dhcp_client",
    "lease_time_remaining",
    "associated_device",
    "remote_associated_device",
    "layer1_interface",
    "layer3_interface",
    "vendor_class_id",
    "client_id",
    "user_class_id",
    "host_name",
    "active",
    "lease_start",
    "lease_duration",
    "interface_type",
    "detected_device_type",
    "active_last_change",
    "user_friendly_name",
    "user_host_name",
    "user_device_type",
    "icon",
    "room",
    "blacklist_enable",
    "blacklisted",
    "unblock_hours_count",
    "blacklist_status",
    "blacklisted_according_to_schedule",
    "blacklisted_schedule",
    "hidden",
    "options",
    "vendor_class_i_dv6",
    "sysfs_id",
    "i_pv4_addresses",
    "i_pv6_addresses",
    "device_type_association",
    "i_pv6_lease_start",
    "i_pv6_lease_duration",
    "i_pv6_lease_time_remaining",
    "i_pv6_client_id",
];

#[test]
fn decamelize_fixture_keys() {
    // Arrange — the first host map of the committed hosts fixture.
    let reply = fixture("hosts.json");
    let first_host = reply
        .pointer("/reply/actions/0/callbacks/0/parameters/value/0")
        .expect("hosts fixture carries one host");
    let mut host = first_host.clone();

    // Act
    decamelize(&mut host);

    // Assert — the pyhumps outputs are present at the top level.
    let object = host.as_object().expect("a host is an object");
    for key in HOST_SNAKE_KEYS {
        assert!(object.contains_key(key), "missing key {key:?}");
    }
    assert_no_camel_keys(&host);
}

#[test]
fn decamelize_leaves_up_unchanged() {
    // Arrange — pyhumps returns an all-uppercase string unchanged.
    let mut value = json!("UP");

    // Act
    decamelize(&mut value);

    // Assert
    assert_eq!(value, json!("UP"));
}

/// Set the first host's `PhysAddress` from `hosts.json`.
const HOST_MAC: &str = "11:22:33:AA:BB:CC";
/// Set the aggregate `DeviceInfo`'s `MACAddress` from `device_info.json`.
const DEVICE_INFO_MAC: &str = "01:23:45:67:89:AB";

/// Clone one fixture pointer and decamelize it like the oracle does.
fn decamelized_pointer(reply: &Value, pointer: &str) -> Value {
    let mut value = reply
        .pointer(pointer)
        .expect("fixture pointer resolves")
        .clone();
    decamelize(&mut value);
    value
}

#[test]
fn device_parses_first_host() {
    // Arrange — the first host map of the committed fixture, walked the way
    // the oracle walks one action value (`client.py:228`).
    let reply = fixture("hosts.json");
    let value = decamelized_pointer(&reply, "/reply/actions/0/callbacks/0/parameters/value/0");

    // Act
    let device: Device = serde_json::from_value(value).expect("host parses as Device");

    // Assert
    assert_eq!(device.uid, Some(1));
    assert_eq!(device.alias.as_deref(), Some("cpe-1"));
    assert_eq!(device.phys_address.as_deref(), Some(HOST_MAC));
    assert_eq!(device.active, Some(false));
    assert_eq!(device.interface_type.as_deref(), Some("Ethernet"));
    assert_eq!(device.id(), Some(HOST_MAC.to_uppercase()));
    assert_eq!(device.name(), Some("MyPhone"));
}

#[test]
fn device_parses_hosts_fixture() {
    // Arrange — the whole host list, decamelized in one walk.
    let reply = fixture("hosts.json");
    let value = decamelized_pointer(&reply, "/reply/actions/0/callbacks/0/parameters/value");

    // Act
    let devices: Vec<Device> = serde_json::from_value(value).expect("hosts parse as devices");

    // Assert
    assert_eq!(devices.len(), 2);
}

#[test]
fn device_info_parses_fixture() {
    // Arrange — the aggregate `DeviceInfo` object inside the callback value.
    let reply = fixture("device_info.json");
    let value = decamelized_pointer(
        &reply,
        "/reply/actions/0/callbacks/0/parameters/value/DeviceInfo",
    );

    // Act
    let info: DeviceInfo = serde_json::from_value(value).expect("DeviceInfo parses");

    // Assert
    assert_eq!(info.mac_address.as_deref(), Some(DEVICE_INFO_MAC));
    assert_eq!(info.model_name, Some(json!("FAST3896_CUSTOM")));
    assert_eq!(
        info.software_version.as_deref(),
        Some("FAST3896_CUSTOM_sw12.34.56.78i-9")
    );
    assert_eq!(info.snmp, Some(false));
    assert_eq!(info.clid.as_deref(), Some(""));
    assert_eq!(info.id(), Some(DEVICE_INFO_MAC));
}

#[test]
fn device_info_aggregate_allows_missing_mac() {
    // Arrange — an aggregate reply with no `MACAddress` key.
    let value = json!({});

    // Act
    let info: DeviceInfo = serde_json::from_value(value).expect("empty aggregate parses");

    // Assert
    assert_eq!(info.mac_address, None);
}

#[test]
fn device_unknown_keys_are_dropped() {
    // Arrange — both models omit `deny_unknown_fields`, like the oracle's
    // filtering `**kwargs` constructors (`models.py:54,117`).
    let device_value = json!({"uid": 1, "SomeUnknownKey": 1});
    let info_value = json!({"mac_address": DEVICE_INFO_MAC, "SomeUnknownKey": 1});

    // Act
    let device: Device = serde_json::from_value(device_value).expect("device drops the key");
    let info: DeviceInfo = serde_json::from_value(info_value).expect("DeviceInfo drops the key");

    // Assert
    assert_eq!(device.uid, Some(1));
    assert_eq!(info.mac_address.as_deref(), Some(DEVICE_INFO_MAC));
}

#[test]
fn device_info_snmp_clid_renames() {
    // Arrange — decamelize leaves these two keys unchanged, so the model needs
    // an explicit rename (`models.py:106,110`; spike §5.4).
    let value = json!({"SNMP": true, "CLID": "abc"});

    // Act
    let info: DeviceInfo = serde_json::from_value(value).expect("renamed keys parse");

    // Assert
    assert_eq!(info.snmp, Some(true));
    assert_eq!(info.clid.as_deref(), Some("abc"));
}

#[test]
fn device_info_tolerates_aggregate_type_drift() {
    // Arrange — the oracle's `**kwargs` constructor stores the value each
    // wire leaf carries without enforcing the dataclass annotation
    // (`models.py:117-121`), so the model keeps a `Value`. The committed
    // fixture carries a string `GUIAPIVersion` and an array `Locations`.
    let reply = fixture("device_info.json");
    let value = decamelized_pointer(
        &reply,
        "/reply/actions/0/callbacks/0/parameters/value/DeviceInfo",
    );

    // Act
    let fixture_info: DeviceInfo = serde_json::from_value(value).expect("fixture parses");

    // Assert — the wire values survive verbatim, not coerced or dropped.
    assert_eq!(fixture_info.guiapi_version, Some(json!("1.23")));
    assert_eq!(fixture_info.locations, Some(json!([])));

    // Arrange — a numeric `GUIAPIVersion` stays a JSON number, and a string
    // `Locations` stays a string.
    let direct = json!({"guiapi_version": 7.5, "locations": "Paris"});

    // Act
    let info: DeviceInfo = serde_json::from_value(direct).expect("direct values parse");

    // Assert
    assert_eq!(info.guiapi_version, Some(json!(7.5)));
    assert_eq!(info.locations, Some(json!("Paris")));
}

#[test]
fn device_ipv4_fields_stay_none() {
    // Arrange — the walked form of the wire keys. The oracle's `**kwargs`
    // constructor never matches `i_pv4_addresses` to `ipv4_addresses`, so the
    // field stays unset (spike §5.3).
    let value = json!({
        "uid": 1,
        "i_pv4_addresses": ["10.0.0.1"],
        "i_pv6_addresses": ["::1"],
        "vendor_class_i_dv6": "abc",
    });

    // Act
    let device: Device = serde_json::from_value(value).expect("walked host parses");

    // Assert
    assert_eq!(device.ipv4_addresses, None);
    assert_eq!(device.ipv6_addresses, None);
    assert_eq!(device.vendor_class_idv6, None);
}

#[test]
fn device_derived_id_and_name() {
    // Arrange — no `phys_address`, and both name fields set.
    let device = Device {
        user_host_name: Some("MyPhone".to_owned()),
        host_name: Some(json!("router")),
        ..Device::default()
    };

    // Act and Assert
    assert_eq!(device.id(), None);
    assert_eq!(device.name(), Some("MyPhone"));

    // Arrange — only the host name.
    let fallback = Device {
        host_name: Some(json!("router")),
        ..Device::default()
    };

    // Act and Assert
    assert_eq!(fallback.name(), Some("router"));
    assert_eq!(Device::default().name(), None);
}

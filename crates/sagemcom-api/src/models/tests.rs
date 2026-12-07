// SPDX-License-Identifier: MIT

//! Unit tests for the pinned pyhumps decamelize walker.

use std::path::Path;

use serde_json::{Map, Value, json};

use super::{decamelize, decamelize_key};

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

// SPDX-License-Identifier: MIT

//! Unit tests for the model layer: the pinned pyhumps decamelize walker, the
//! four `PARITY.md` §3.4 models, and the oracle model assertions.
//!
//! The §3.4 suite anchor is `model_suite_fixtures_cover_implemented_rows`: it
//! proves every model row has a committed fixture that parses, and that the
//! two synthesized fixtures are labelled `kind: "synthesized"` in the
//! manifest. The named row tests it anchors are `device_parses_hosts_fixture`
//! and `model_assertions_match_hosts` for `Device`,
//! `device_info_parses_fixture` and `model_assertions_match_device_info` for
//! `DeviceInfo`, `port_mappings_synthetic_parses` for `PortMapping`, and
//! `model_speedtest_block_traffic_false` plus `model_speedtest_synthetic` for
//! `SpeedTestResult` (RD-1 and RD-3).

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::ApiError;

use super::{
    Device, DeviceInfo, PortMapping, SpeedTestResult, WanStatus, decamelize, decamelize_key,
    format_timestamp, parse_bool, parse_speed_test_history,
};

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/python-sagemcom-api")
        .join(name);
    let bytes = std::fs::read(&path).expect("fixture is readable");
    serde_json::from_slice(&bytes).expect("fixture is JSON")
}

/// Load the oracle model assertions written by `scripts/model-fixtures.py`.
fn model_assertions() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/model-assertions.json");
    let bytes = std::fs::read(&path).expect("model assertions are readable");
    serde_json::from_slice(&bytes).expect("model assertions are JSON")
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

/// Assert that every object key is non-empty after one `decamelize` walk.
///
/// A whitespace-only key is the only input that decamelizes to an empty key,
/// and the committed fixtures carry none. This walk checks every depth.
fn assert_no_empty_key(value: &Value) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                assert!(!key.is_empty(), "empty key after decamelize");
                assert_no_empty_key(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                assert_no_empty_key(item);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

#[test]
fn decamelize_fixture_keys() {
    // Arrange — the first host of the hosts fixture and the aggregate value of
    // the device-info fixture, which carries 161 keys at all depths.
    let hosts = fixture("hosts.json");
    let device_info = fixture("device_info.json");
    let first_host = hosts
        .pointer("/reply/actions/0/callbacks/0/parameters/value/0")
        .expect("hosts fixture carries one host");
    let info_value = device_info
        .pointer("/reply/actions/0/callbacks/0/parameters/value")
        .expect("device_info fixture carries one value");
    let mut host = first_host.clone();
    let mut info = info_value.clone();

    // Act
    decamelize(&mut host);
    decamelize(&mut info);

    // Assert — the pyhumps outputs are present at the host top level, and the
    // device-info walk never panics and never leaves an empty key.
    let object = host.as_object().expect("a host is an object");
    for key in HOST_SNAKE_KEYS {
        assert!(object.contains_key(key), "missing key {key:?}");
    }
    assert_no_camel_keys(&host);
    assert_no_empty_key(&info);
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

/// Assert the one captured IPv4 address (`cli.py:895-901`).
fn assert_wan_ipv4(wan: &WanStatus) {
    assert_eq!(wan.ipv4.len(), 1);
    let ipv4 = wan.ipv4.first().expect("one IPv4 address");
    assert_eq!(ipv4.ip_address.as_deref(), Some("<redacted-ipv4>"));
    assert_eq!(ipv4.subnet_mask.as_deref(), Some("<redacted-ipv4>"));
    assert_eq!(ipv4.ip_gateway.as_deref(), Some("<redacted-ipv4>"));
    assert_eq!(ipv4.dns.as_deref(), Some("<redacted-ipv4>,<redacted-ipv4>"));
    assert_eq!(ipv4.addressing_type.as_deref(), Some("IPCP"));
    assert_eq!(ipv4.status.as_deref(), Some("ENABLED"));
}

/// Assert the captured IPv6 addresses (`cli.py:902-906`).
fn assert_wan_ipv6(wan: &WanStatus) {
    assert_eq!(wan.ipv6.len(), 3);
    let ipv6 = wan.ipv6.first().expect("one IPv6 address");
    assert_eq!(ipv6.ip_address.as_deref(), Some("<redacted-ipv6>"));
    assert_eq!(ipv6.origin.as_deref(), Some("AUTOCONFIGURED"));
    assert_eq!(ipv6.ip_address_status.as_deref(), Some("PREFERRED"));
}

/// Assert the captured IPv6 prefixes (`cli.py:907-912`).
fn assert_wan_ipv6_prefixes(wan: &WanStatus) {
    assert_eq!(wan.ipv6_prefixes.len(), 4);
    let prefix = wan.ipv6_prefixes.first().expect("one IPv6 prefix");
    assert_eq!(prefix.prefix.as_deref(), Some("<redacted-ipv6>/64"));
    assert_eq!(prefix.origin.as_deref(), Some("AUTOCONFIGURED"));
    assert_eq!(prefix.prefix_status.as_deref(), Some("PREFERRED"));
}

/// Assert the six captured traffic counters (`cli.py:913-916`).
fn assert_wan_stats(wan: &WanStatus) {
    assert_eq!(wan.stats.bytes_sent, Some(json!("21749412855")));
    assert_eq!(wan.stats.bytes_received, Some(json!("23318811268")));
    assert_eq!(wan.stats.errors_sent, Some(json!(0)));
    assert_eq!(wan.stats.errors_received, Some(json!(0)));
    assert_eq!(wan.stats.discard_packets_sent, Some(json!(0)));
    assert_eq!(wan.stats.discard_packets_received, Some(json!(0)));
}

#[test]
fn model_wan_status_fixture() {
    // Arrange — the committed live `IP_DATA` read wrapped as a legacy reply
    // (`docs/captures/live-read-20261206T160458.txt:34`, redacted). The walker
    // renames `Interface` to `interface`; the model deserializes that object.
    let reply = fixture("wan_ip_data.json");
    let value = decamelized_pointer(&reply, "/reply/actions/0/callbacks/0/parameters/value");
    let interface = value
        .get("interface")
        .expect("the walked value carries interface")
        .clone();

    // Act
    let wan: WanStatus = serde_json::from_value(interface).expect("WAN status parses");

    // Assert — the six projected leaves of `cli.py:892-916`.
    assert_eq!(wan.status, "UP");
    assert_eq!(wan.ifname.as_deref(), Some("ppp0"));
    assert_eq!(wan.last_change_secs, Some(88_255));
    assert_wan_ipv4(&wan);
    assert_wan_ipv6(&wan);
    assert_wan_ipv6_prefixes(&wan);
    assert_wan_stats(&wan);
}

#[test]
fn model_suite_fixtures_cover_implemented_rows() {
    // Arrange — one committed fixture per `PARITY.md` §3.4 model row.
    let hosts = fixture("hosts.json");
    let device_value = decamelized_pointer(&hosts, "/reply/actions/0/callbacks/0/parameters/value");
    let info_reply = fixture("device_info.json");
    let info_value = decamelized_pointer(
        &info_reply,
        "/reply/actions/0/callbacks/0/parameters/value/DeviceInfo",
    );
    let mapping_value = fixture("port_mappings_synthetic.json");
    let history = fixture("speed_test_results_synthetic.json");

    // Act — parse each fixture through its model's entry point.
    let devices: Vec<Device> = serde_json::from_value(device_value).expect("hosts parse");
    let info: DeviceInfo = serde_json::from_value(info_value).expect("DeviceInfo parses");
    let mappings: Vec<PortMapping> =
        serde_json::from_value(mapping_value).expect("port mappings parse");
    let results = parse_speed_test_history(&history).expect("speed test history parses");

    // Assert — every §3.4 model parses its committed fixture.
    assert_eq!(devices.len(), 2);
    assert_eq!(info.id(), Some(DEVICE_INFO_MAC));
    assert_eq!(mappings.len(), 2);
    assert_eq!(results.len(), 2);

    // Assert — the two synthesized fixtures are labelled as synthesized, so
    // the manifest never claims oracle evidence for them (`PARITY.md` §5.6).
    let manifest = fixture("manifest.json");
    for name in [
        "port_mappings_synthetic.json",
        "speed_test_results_synthetic.json",
    ] {
        let pointer = format!("/fixtures/{name}/kind");
        assert_eq!(
            manifest.pointer(&pointer),
            Some(&json!("synthesized")),
            "manifest kind for {name}"
        );
    }
}

#[test]
fn model_assertions_match_device_info() {
    // Arrange — the aggregate `DeviceInfo` walked with the pinned pyhumps
    // output, and the oracle values `scripts/model-fixtures.py` read from the
    // same reply (`fixtures/model-assertions.json`).
    let reply = fixture("device_info.json");
    let value = decamelized_pointer(
        &reply,
        "/reply/actions/0/callbacks/0/parameters/value/DeviceInfo",
    );
    let info: DeviceInfo = serde_json::from_value(value).expect("DeviceInfo parses");
    let assertions = model_assertions();
    let expected = assertions
        .get("device_info")
        .and_then(Value::as_object)
        .expect("device_info assertions are an object");

    // Act — the model's asserted fields, keyed as the oracle script keys them.
    let actual = json!({
        "mac_address": &info.mac_address,
        "serial_number": &info.serial_number,
        "model_name": &info.model_name,
        "model_number": &info.model_number,
        "product_class": &info.product_class,
        "software_version": &info.software_version,
        "hardware_version": &info.hardware_version,
        "gui_firmware_version": &info.gui_firmware_version,
        "guiapi_version": &info.guiapi_version,
        "snmp": info.snmp,
        "clid": &info.clid,
        "up_time": info.up_time,
        "reboot_count": info.reboot_count,
        "id": info.id(),
    });

    // Assert — the oracle's fourteen values, field by field.
    assert_eq!(expected.len(), 14);
    for (key, value) in expected {
        assert_eq!(
            actual.get(key.as_str()),
            Some(value),
            "DeviceInfo field {key}"
        );
    }
}

#[test]
fn model_assertions_match_hosts() {
    // Arrange — the whole host list, decamelized in one walk, and the oracle
    // values `scripts/model-fixtures.py` read from the same reply.
    let reply = fixture("hosts.json");
    let value = decamelized_pointer(&reply, "/reply/actions/0/callbacks/0/parameters/value");
    let devices: Vec<Device> = serde_json::from_value(value).expect("hosts parse as devices");
    let assertions = model_assertions();
    let expected = assertions
        .get("hosts")
        .and_then(Value::as_array)
        .expect("hosts assertions are a list");

    // Assert — one oracle row per parsed host, in fixture order.
    assert_eq!(expected.len(), devices.len());
    for (index, (device, expected_host)) in devices.iter().zip(expected).enumerate() {
        let actual = json!({
            "uid": device.uid,
            "alias": &device.alias,
            "phys_address": &device.phys_address,
            "ip_address": &device.ip_address,
            "host_name": &device.host_name,
            "user_host_name": &device.user_host_name,
            "active": device.active,
            "interface_type": &device.interface_type,
            "detected_device_type": &device.detected_device_type,
            "id": device.id(),
            "name": device.name(),
        });
        let expected_fields = expected_host
            .as_object()
            .expect("a host assertion is an object");
        assert_eq!(expected_fields.len(), 11);
        for (key, value) in expected_fields {
            assert_eq!(
                actual.get(key.as_str()),
                Some(value),
                "host {index} field {key}"
            );
        }
    }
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

#[test]
fn device_derived_id_and_name_empty_strings() {
    // Arrange — the oracle treats an empty physical address as absent
    // (`phys_address.upper() if phys_address else None`) and an empty
    // `user_host_name` as falsy (`user_host_name or host_name`)
    // (`models.py:35-46`).
    let empty_everything = Device {
        phys_address: Some(String::new()),
        user_host_name: Some(String::new()),
        host_name: Some(json!("")),
        ..Device::default()
    };
    let empty_user_name = Device {
        phys_address: Some("11:22:33:aa:bb:cc".to_owned()),
        user_host_name: Some(String::new()),
        host_name: Some(json!("router")),
        ..Device::default()
    };

    // Act and Assert
    assert_eq!(empty_everything.id(), None);
    assert_eq!(empty_everything.name(), None);
    assert_eq!(empty_user_name.id(), Some("11:22:33:AA:BB:CC".to_owned()));
    assert_eq!(empty_user_name.name(), Some("router"));
}

#[test]
fn device_wrong_typed_leaf_is_rejected() {
    // Arrange — the oracle's dynamic `**kwargs` constructor stores the wire
    // leaf verbatim, so `"true"` would land in `Device.active`. The typed
    // model rejects the wrong type (recorded divergence, `DESIGN.md` §5.2).
    let value = json!({
        "uid": 1,
        "phys_address": "AA:BB:CC:DD:EE:FF",
        "active": "true",
    });

    // Act
    let result = serde_json::from_value::<Device>(value);

    // Assert
    assert!(
        result.is_err(),
        "a string `active` must not parse as a bool"
    );
}

/// Set the first speed-test row's epoch from `speed_test_results_synthetic.json`.
const SPEEDTEST_EPOCH: i64 = 1_700_000_000;
/// Set the UTC rendering of [`SPEEDTEST_EPOCH`] at offset zero.
const SPEEDTEST_EPOCH_UTC: &str = "2023-11-14 22:13:20";

#[test]
fn model_speedtest_synthetic() {
    // Arrange — RD-3: the timestamp renders with an explicit offset, never
    // the host timezone (`models.py:181-186`; `PARITY.md` §7.1).
    let history = fixture("speed_test_results_synthetic.json");

    // Act
    let results = parse_speed_test_history(&history).expect("history parses");

    // Assert — the fixture epoch at offset zero is UTC, and the same epoch
    // shifts by one hour when the offset does.
    let first = results.first().expect("the fixture has a first row");
    assert_eq!(first.timestamp, SPEEDTEST_EPOCH_UTC);
    assert_eq!(
        format_timestamp(SPEEDTEST_EPOCH, 3_600),
        "2023-11-14 23:13:20"
    );
}

#[test]
fn model_speedtest_block_traffic_false() {
    // Arrange — the synthesized history object; its first row carries
    // `"false"`, which the oracle's `bool("false")` would turn into `True`
    // (RD-1, `models.py:181-186`).
    let history = fixture("speed_test_results_synthetic.json");

    // Act
    let results = parse_speed_test_history(&history).expect("history parses");

    // Assert
    assert_eq!(results.len(), 2);
    let first = results.first().expect("the fixture has a first row");
    assert!(!first.block_traffic);
}

#[test]
fn speedtest_empty_history_is_empty() {
    // Arrange — an empty object and a null history both mean "no rows"
    // (`client.py:913-926`).
    let empty = json!({});
    let null = Value::Null;

    // Act
    let from_object = parse_speed_test_history(&empty);
    let from_null = parse_speed_test_history(&null);

    // Assert
    assert_eq!(from_object, Ok(Vec::new()));
    assert_eq!(from_null, Ok(Vec::new()));
}

#[test]
fn speedtest_history_non_object_is_protocol() {
    // Arrange — a history that is neither null nor an object.
    let history = json!("not an object");

    // Act
    let result = parse_speed_test_history(&history);

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[test]
fn speedtest_history_missing_column_is_protocol() {
    // Arrange — the `latency` column is absent.
    let history = json!({
        "timestamp": "1700000000",
        "selected_server_address": "a",
        "block_traffic": "false",
        "upload": "1.5",
        "download": "10.5"
    });

    // Act
    let result = parse_speed_test_history(&history);

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[test]
fn speedtest_history_unequal_columns_is_protocol() {
    // Arrange — two timestamps but one server address.
    let history = json!({
        "timestamp": "1700000000,1700000100",
        "selected_server_address": "a",
        "block_traffic": "false,true",
        "latency": "10,20",
        "upload": "1.5,2.5",
        "download": "10.5,20.5"
    });

    // Act
    let result = parse_speed_test_history(&history);

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[test]
fn speedtest_history_invalid_timestamp_is_protocol() {
    // Arrange — a timestamp column that is not an integer.
    let history = json!({
        "timestamp": "not-an-epoch",
        "selected_server_address": "a",
        "block_traffic": "false",
        "latency": "10",
        "upload": "1.5",
        "download": "10.5"
    });

    // Act
    let result = parse_speed_test_history(&history);

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[test]
fn speedtest_history_invalid_float_is_protocol() {
    // Arrange — an upload column that is not a float.
    let history = json!({
        "timestamp": "1700000000",
        "selected_server_address": "a",
        "block_traffic": "false",
        "latency": "10",
        "upload": "slow",
        "download": "10.5"
    });

    // Act
    let result = parse_speed_test_history(&history);

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[test]
fn speedtest_timestamp_utc() {
    // Act and Assert — the pinned epoch, plus the Unix epoch and one second
    // before it, which exercises the negative-day conversion.
    assert_eq!(format_timestamp(SPEEDTEST_EPOCH, 0), SPEEDTEST_EPOCH_UTC);
    assert_eq!(format_timestamp(0, 0), "1970-01-01 00:00:00");
    assert_eq!(format_timestamp(-1, 0), "1969-12-31 23:59:59");
}

#[test]
fn speedtest_timestamp_extremes() {
    // Act — the shift saturates, so both extremes render without a panic.
    let max = format_timestamp(i64::MAX, i64::MAX);
    let min = format_timestamp(i64::MIN, i64::MIN);

    // Assert — saturation pins the output to the unshifted extreme, and the
    // clock fields stay in range.
    assert_eq!(max, format_timestamp(i64::MAX, 0));
    assert_eq!(min, format_timestamp(i64::MIN, 0));
    assert_eq!(max.matches(':').count(), 2);
    assert_eq!(min.matches(':').count(), 2);
}

#[test]
fn speedtest_timestamp_applies_offset() {
    // Act and Assert — RD-3's explicit offset moves the wall clock, never the
    // host timezone.
    assert_eq!(
        format_timestamp(SPEEDTEST_EPOCH, 3_600),
        "2023-11-14 23:13:20"
    );
    assert_eq!(
        format_timestamp(SPEEDTEST_EPOCH, -3_600),
        "2023-11-14 21:13:20"
    );
}

#[test]
fn parse_bool_parses_both_spellings() {
    // Arrange — the wire carries lowercase, but the oracle's truthiness never
    // looks at case (`models.py:184`).
    let table = [
        ("true", true),
        ("TRUE", true),
        ("false", false),
        ("False", false),
    ];

    // Act and Assert
    for (input, expected) in table {
        assert_eq!(parse_bool(input), Ok(expected), "input {input:?}");
    }
}

#[test]
fn parse_bool_rejects_unknown() {
    // Arrange — an empty string and a non-boolean word.
    let empty = parse_bool("");
    let other = parse_bool("yes");

    // Act and Assert — RD-1 replaces `bool(...)` truthiness with an explicit
    // parse, so an unrecognised spelling is a protocol error.
    assert!(matches!(empty, Err(ApiError::Protocol(_))));
    assert!(matches!(other, Err(ApiError::Protocol(_))));
}

#[test]
fn port_mapping_requires_uid() {
    // Arrange — the required `uid` field is omitted.
    let missing_uid = json!({"enable": true});

    // Act
    let error = serde_json::from_value::<PortMapping>(missing_uid)
        .expect_err("a mapping without uid is rejected");

    // Assert — the error names the exact missing field.
    assert!(
        error.to_string().contains("missing field `uid`"),
        "unexpected error: {error}"
    );
}

#[test]
fn port_mapping_requires_enable() {
    // Arrange — the required `enable` field is omitted.
    let missing_enable = json!({"uid": 1});

    // Act
    let error = serde_json::from_value::<PortMapping>(missing_enable)
        .expect_err("a mapping without enable is rejected");

    // Assert — the error names the exact missing field.
    assert!(
        error.to_string().contains("missing field `enable`"),
        "unexpected error: {error}"
    );
}

#[test]
fn port_mapping_has_no_remote_host() {
    // Arrange — a mapping built by hand, then the synthesized fixture whose
    // first row carries a `remote_host` key the model must ignore
    // (`PARITY.md` §5.6).
    let mapping = PortMapping {
        uid: 1,
        enable: true,
        status: Some("Enabled".to_owned()),
        alias: Some("web".to_owned()),
        external_interface: Some("WAN1".to_owned()),
        all_external_interfaces: Some(false),
        lease_duration: Some(3_600),
        external_port: Some(8_080),
        external_port_end_range: Some(8_080),
        internal_interface: Some("LAN1".to_owned()),
        internal_port: Some(80),
        protocol: Some("TCP".to_owned()),
        service: Some("HTTP".to_owned()),
        internal_client: Some("192.168.1.10".to_owned()),
        public_ip: Some("203.0.113.7".to_owned()),
        description: Some("web server".to_owned()),
        creator: Some("admin".to_owned()),
        target: Some("192.168.1.10".to_owned()),
        lease_start: Some("2026-12-06 10:00:00".to_owned()),
    };

    // Act
    let value = serde_json::to_value(&mapping).expect("mapping serializes");
    let map: Vec<PortMapping> =
        serde_json::from_value(fixture("port_mappings_synthetic.json")).expect("fixture parses");

    // Assert — the model never serialises `remote_host`, and the fixture's
    // unknown key is dropped on the way in.
    let object = value
        .as_object()
        .expect("a mapping serialises as an object");
    assert!(!object.contains_key("remote_host"));
    assert_eq!(map.len(), 2);
}

#[test]
fn port_mappings_synthetic_parses() {
    // Arrange — the synthesized two-row list (`models.py:132-167`).
    let value = fixture("port_mappings_synthetic.json");
    let expected_first = PortMapping {
        uid: 1,
        enable: true,
        status: Some("Enabled".to_owned()),
        alias: Some("web".to_owned()),
        external_interface: Some("WAN1".to_owned()),
        all_external_interfaces: Some(false),
        lease_duration: Some(3_600),
        external_port: Some(8_080),
        external_port_end_range: Some(8_080),
        internal_interface: Some("LAN1".to_owned()),
        internal_port: Some(80),
        protocol: Some("TCP".to_owned()),
        service: Some("HTTP".to_owned()),
        internal_client: Some("192.168.1.10".to_owned()),
        public_ip: Some("203.0.113.7".to_owned()),
        description: Some("web server".to_owned()),
        creator: Some("admin".to_owned()),
        target: Some("192.168.1.10".to_owned()),
        lease_start: Some("2026-12-06 10:00:00".to_owned()),
    };
    let expected_second = PortMapping {
        uid: 2,
        enable: false,
        status: Some("Disabled".to_owned()),
        alias: Some("nas".to_owned()),
        external_interface: Some("WAN1".to_owned()),
        all_external_interfaces: Some(true),
        lease_duration: Some(0),
        external_port: Some(2_222),
        external_port_end_range: Some(2_222),
        internal_interface: Some("LAN2".to_owned()),
        internal_port: Some(22),
        protocol: Some("TCP".to_owned()),
        service: Some("SSH".to_owned()),
        internal_client: Some("192.168.1.20".to_owned()),
        public_ip: Some("203.0.113.7".to_owned()),
        description: Some("nas ssh".to_owned()),
        creator: Some("admin".to_owned()),
        target: Some("192.168.1.20".to_owned()),
        lease_start: Some("2026-12-06 10:05:00".to_owned()),
    };

    // Act
    let mappings: Vec<PortMapping> = serde_json::from_value(value).expect("fixture parses");

    // Assert — every field of both rows, so a renamed serde field fails here.
    assert_eq!(mappings.len(), 2);
    assert_eq!(mappings.first(), Some(&expected_first));
    assert_eq!(mappings.get(1), Some(&expected_second));
}

#[test]
fn speedtest_history_invalid_boolean_is_protocol() {
    // Arrange — a block-traffic column that is not `true`/`false`.
    let history = json!({
        "timestamp": "1700000000",
        "selected_server_address": "a",
        "block_traffic": "yes",
        "latency": "10",
        "upload": "1.5",
        "download": "10.5"
    });

    // Act
    let result = parse_speed_test_history(&history);

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[test]
fn speedtest_history_invalid_download_is_protocol() {
    // Arrange — a download column that is not a float.
    let history = json!({
        "timestamp": "1700000000",
        "selected_server_address": "a",
        "block_traffic": "false",
        "latency": "10",
        "upload": "1.5",
        "download": "fast"
    });

    // Act
    let result = parse_speed_test_history(&history);

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[test]
fn speedtest_history_fixture_parses() {
    // Arrange — the synthesized history object (`client.py:913-926`).
    let history = fixture("speed_test_results_synthetic.json");

    // Act
    let results: Vec<SpeedTestResult> = parse_speed_test_history(&history).expect("history parses");

    // Assert
    assert_eq!(results.len(), 2);
    let first = results.first().expect("the fixture has a first row");
    assert_eq!(first.timestamp, SPEEDTEST_EPOCH_UTC);
    assert_eq!(first.selected_server_address, "a");
    assert_eq!(first.latency, "10");
    assert_eq!(first.upload, 1.5);
    assert_eq!(first.download, 10.5);

    let second = results.get(1).expect("the fixture has a second row");
    assert_eq!(second.timestamp, "2023-11-14 22:15:00");
    assert_eq!(second.selected_server_address, "b");
    assert!(second.block_traffic);
    assert_eq!(second.latency, "20");
    assert_eq!(second.upload, 2.5);
    assert_eq!(second.download, 20.5);
}

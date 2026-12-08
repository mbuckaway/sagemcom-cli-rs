// SPDX-License-Identifier: MIT

//! Unit tests for the CLI read-leaf row builders.
//!
//! Each builder mirrors one oracle projection. A `get_many` leaf keeps the
//! wire keys, because the client does not decamelize that path; a
//! `get_value_by_xpath` leaf receives decamelized keys.

use sagemcom_api::{Device, WanIpv4Address, WanIpv6Address, WanIpv6Prefix, WanStats, WanStatus};
use serde_json::{Value, json};

use super::{
    dns_row, fiber_row, host_row, info_row, is_truthy, lan_row, leds_row, list, reference_tail,
    scalars, status_row, unwrap_single, voice_row, wan_row,
};

/// Build one `get_many` result from named values.
fn named(pairs: &[(&str, Value)]) -> Vec<(String, Option<Value>)> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), Some(value.clone())))
        .collect()
}

// ---------------------------------------------------------------- hosts

#[test]
fn test_host_row_projects_the_oracle_fields() {
    // Arrange
    let host = Device {
        uid: Some(1),
        user_friendly_name: Some("laptop".to_owned()),
        ip_address: Some("192.0.2.10".to_owned()),
        phys_address: Some("AA:BB:CC:00:00:01".to_owned()),
        active: Some(true),
        interface_type: Some("Ethernet".to_owned()),
        address_source: Some("DHCP".to_owned()),
        user_device_type: Some(json!("COMPUTER")),
        lease_time_remaining: Some(3600),
        associated_device: Some(json!("Device/Hosts/Hosts/Host[AA:BB:CC:00:00:01]")),
        ..Device::default()
    };

    // Act
    let row = host_row(&host);

    // Assert
    assert_eq!(
        row,
        json!({
            "uid": 1,
            "name": "laptop",
            "ip": "192.0.2.10",
            "mac": "AA:BB:CC:00:00:01",
            "active": true,
            "link": "Ethernet:AA:BB:CC:00:00:01",
            "src": "DHCP",
            "type": "COMPUTER",
            "lease_s": 3600,
        })
    );
}

#[test]
fn test_host_row_missing_name_falls_back_to_the_mac() {
    // Arrange — every name leaf is absent (`cli.py:492-497`).
    let host = Device {
        phys_address: Some("AA:BB:CC:00:00:03".to_owned()),
        active: Some(true),
        ..Device::default()
    };

    // Act
    let row = host_row(&host);

    // Assert
    assert_eq!(row.get("name"), Some(&json!("AA:BB:CC:00:00:03")));
    assert_eq!(row.get("type"), Some(&Value::Null));
    assert_eq!(row.get("link"), Some(&json!("")));
}

#[test]
fn test_host_row_user_friendly_name_that_is_a_mac_falls_through() {
    // Arrange — the oracle rejects a MAC as a friendly name (`cli.py:493-497`).
    let host = Device {
        user_friendly_name: Some("AA:BB:CC:00:00:09".to_owned()),
        host_name: Some(json!("rpi")),
        phys_address: Some("AA:BB:CC:00:00:09".to_owned()),
        ..Device::default()
    };

    // Act
    let row = host_row(&host);

    // Assert
    assert_eq!(row.get("name"), Some(&json!("rpi")));
}

#[test]
fn test_host_row_link_without_an_associated_device_is_the_interface() {
    // Arrange
    let host = Device {
        interface_type: Some("WiFi".to_owned()),
        ..Device::default()
    };

    // Act
    let row = host_row(&host);

    // Assert
    assert_eq!(row.get("link"), Some(&json!("WiFi")));
}

#[test]
fn test_host_row_type_prefers_the_user_device_type() {
    // Arrange
    let host = Device {
        user_device_type: Some(json!("TV")),
        detected_device_type: Some("PRINTER".to_owned()),
        ..Device::default()
    };

    // Act
    let row = host_row(&host);

    // Assert
    assert_eq!(row.get("type"), Some(&json!("TV")));
}

#[test]
fn test_host_row_type_falls_back_to_the_detected_type() {
    // Arrange
    let host = Device {
        detected_device_type: Some("PRINTER".to_owned()),
        ..Device::default()
    };

    // Act
    let row = host_row(&host);

    // Assert
    assert_eq!(row.get("type"), Some(&json!("PRINTER")));
}

// ---------------------------------------------------------------- status

/// Build the five `get_many` values of the full `status` case.
fn status_fixture() -> Vec<(String, Option<Value>)> {
    named(&[
        (
            "info",
            json!({
                "ModelName": "FAST3896",
                "SoftwareVersion": "sw1.2.3",
                "SerialNumber": "SER-1",
                "UpTime": 3600,
                "RebootCount": 7,
                "ProcessStatus": {"CPUUsage": 12},
                "MemoryStatus": {"Total": 200, "Available": 50},
                "TemperatureStatus": {"TemperatureSensors": [{"Value": 42}, {"Value": 44}]},
            }),
        ),
        (
            "wan",
            json!({
                "Status": "UP",
                "IPv4Addresses": [
                    {"IPAddress": "203.0.113.7", "IPGateway": "203.0.113.1", "Dns": "203.0.113.53"}
                ],
                "IPv6Prefixes": [
                    {"Prefix": "2001:db8::/56"},
                    {"Origin": "Static"},
                    {"Prefix": ""}
                ],
            }),
        ),
        (
            "optical",
            json!({
                "Status": "UP",
                "OpticalSignalLevel": -19_800,
                "TransmitOpticalLevel": 3_200,
                "Alarm": "NO_ALARM",
            }),
        ),
        (
            "ssids",
            json!([{"Alias": "RADIO2G4", "SSID": "home", "Enable": true, "Status": "UP"}]),
        ),
        ("hosts", json!([{"Active": true}, {"Active": false}, {}])),
    ])
}

/// Build the expected row of the full `status` case.
fn status_expected() -> Value {
    json!({
        "model": "FAST3896",
        "fw": "sw1.2.3",
        "serial": "SER-1",
        "uptime_s": 3600,
        "reboots": 7,
        "cpu_pct": 12,
        "mem_used_pct": 75.0,
        "temp_c": 42,
        "wan": {
            "status": "UP",
            "ipv4": "203.0.113.7",
            "gw": "203.0.113.1",
            "dns": "203.0.113.53",
            "ipv6_prefix": ["2001:db8::/56"],
        },
        "fiber": {"status": "UP", "rx_dbm": -19.8, "tx_dbm": 3.2, "alarm": "NO_ALARM"},
        "wifi": [{"alias": "RADIO2G4", "ssid": "home", "on": true, "status": "UP"}],
        "hosts_active": 1,
        "hosts_known": 3,
    })
}

#[test]
fn test_status_row_projects_the_oracle_fields() {
    // Arrange
    let values = status_fixture();

    // Act
    let row = status_row(&values);

    // Assert
    assert_eq!(row, status_expected());
}

#[test]
fn test_status_row_absent_sections_keep_null_fields() {
    // Arrange — every section is missing from the reply.
    let values = vec![
        ("info".to_owned(), None),
        ("wan".to_owned(), None),
        ("optical".to_owned(), None),
        ("ssids".to_owned(), None),
        ("hosts".to_owned(), None),
    ];

    // Act
    let row = status_row(&values);

    // Assert
    assert_eq!(
        row,
        json!({
            "model": null,
            "fw": null,
            "serial": null,
            "uptime_s": null,
            "reboots": null,
            "cpu_pct": null,
            "mem_used_pct": null,
            "temp_c": null,
            "wan": {"status": null, "ipv4": null, "gw": null, "dns": null, "ipv6_prefix": []},
            "fiber": {"status": null, "rx_dbm": null, "tx_dbm": null, "alarm": null},
            "wifi": [],
            "hosts_active": 0,
            "hosts_known": 0,
        })
    );
}

#[test]
fn test_status_row_zero_total_memory_is_null() {
    // Arrange — the oracle guards the division with a truthy total.
    let values = named(&[(
        "info",
        json!({"MemoryStatus": {"Total": 0, "Available": 0}}),
    )]);

    // Act
    let row = status_row(&values);

    // Assert
    assert_eq!(row.get("mem_used_pct"), Some(&Value::Null));
}

// ---------------------------------------------------------------- info

#[test]
fn test_info_row_projects_scalars_and_sections() {
    // Arrange — a `get_value_by_xpath` object keeps decamelized keys.
    let info = json!({
        "model_name": "FAST3896",
        "software_version": "sw1.2.3",
        "memory_status": {"total": 200, "available": 50},
        "process_status": {"cpu_usage": 12},
        "temperature_status": {"temperature_sensors": [{"value": 42}]},
        "logging": {"log_level": 4},
    });

    // Act
    let row = info_row(&info, false);

    // Assert
    assert_eq!(
        row,
        json!({
            "model_name": "FAST3896",
            "software_version": "sw1.2.3",
            "MemoryStatus": {"total": 200, "available": 50},
            "CPUUsage": 12,
            "Temperatures": [42],
        })
    );
}

#[test]
fn test_info_row_without_processes_omits_the_process_table() {
    // Arrange — the aggregate always carries `processes`.
    let info = json!({
        "process_status": {
            "processes": [{"PID": 11, "command": "xmo", "size": 100, "cpu_time": 7, "state": "Running"}]
        },
    });

    // Act
    let row = info_row(&info, false);

    // Assert — the row carries no `Processes` key at all.
    assert_eq!(
        row,
        json!({
            "MemoryStatus": null,
            "CPUUsage": null,
            "Temperatures": [],
        })
    );
}

#[test]
fn test_info_row_with_processes_adds_the_process_table() {
    // Arrange
    let info = json!({
        "process_status": {
            "cpu_usage": 12,
            "processes": [
                {"PID": 11, "command": "xmo", "size": 100, "cpu_time": 7, "state": "Running"},
                {"PID": 12},
            ],
        },
    });

    // Act
    let row = info_row(&info, true);

    // Assert
    assert_eq!(
        row,
        json!({
            "MemoryStatus": null,
            "CPUUsage": 12,
            "Temperatures": [],
            "Processes": [
                {"PID": 11, "Command": "xmo", "Size": 100, "CPUTime": 7, "State": "Running"},
                {"PID": 12, "Command": null, "Size": null, "CPUTime": null, "State": null},
            ],
        })
    );
}

#[test]
fn test_info_row_missing_sections_are_empty_or_null() {
    // Arrange
    let info = json!({"model_name": "FAST3896"});

    // Act
    let row = info_row(&info, true);

    // Assert
    assert_eq!(
        row,
        json!({
            "model_name": "FAST3896",
            "MemoryStatus": null,
            "CPUUsage": null,
            "Temperatures": [],
            "Processes": [],
        })
    );
}

// ---------------------------------------------------------------- wan

/// Build the full `WanStatus` of one WAN case.
fn full_wan_status() -> WanStatus {
    WanStatus {
        status: "UP".to_owned(),
        ifname: Some("ppp0".to_owned()),
        last_change_secs: Some(88_255),
        ipv4: vec![WanIpv4Address {
            ip_address: Some("203.0.113.7".to_owned()),
            subnet_mask: Some("255.255.255.0".to_owned()),
            ip_gateway: Some("203.0.113.1".to_owned()),
            dns: Some("203.0.113.53".to_owned()),
            addressing_type: Some("DHCP".to_owned()),
            status: Some("UP".to_owned()),
        }],
        ipv6: vec![WanIpv6Address {
            ip_address: Some("2001:db8::7".to_owned()),
            origin: Some("DHCPv6".to_owned()),
            ip_address_status: Some("PREFERRED".to_owned()),
        }],
        ipv6_prefixes: vec![WanIpv6Prefix {
            prefix: Some("2001:db8::/56".to_owned()),
            origin: Some("Delegated".to_owned()),
            prefix_status: Some("PREFERRED".to_owned()),
        }],
        stats: WanStats {
            bytes_sent: Some(json!(10)),
            bytes_received: Some(json!(20)),
            errors_sent: Some(json!(0)),
            errors_received: Some(json!(1)),
            discard_packets_sent: Some(json!(2)),
            discard_packets_received: Some(json!(3)),
        },
    }
}

/// Build the expected row of the full WAN case.
fn wan_expected() -> Value {
    json!({
        "status": "UP",
        "ifname": "ppp0",
        "last_change_secs": 88_255,
        "ipv4": [{
            "IPAddress": "203.0.113.7",
            "SubnetMask": "255.255.255.0",
            "IPGateway": "203.0.113.1",
            "Dns": "203.0.113.53",
            "AddressingType": "DHCP",
            "Status": "UP",
        }],
        "ipv6": [{
            "IPAddress": "2001:db8::7",
            "Origin": "DHCPv6",
            "IPAddressStatus": "PREFERRED",
        }],
        "ipv6_prefixes": [{
            "Prefix": "2001:db8::/56",
            "Origin": "Delegated",
            "PrefixStatus": "PREFERRED",
        }],
        "stats": {
            "BytesSent": 10,
            "BytesReceived": 20,
            "ErrorsSent": 0,
            "ErrorsReceived": 1,
            "DiscardPacketsSent": 2,
            "DiscardPacketsReceived": 3,
        },
    })
}

#[test]
fn test_wan_row_projects_the_oracle_fields() {
    // Arrange
    let wan = full_wan_status();

    // Act
    let row = wan_row(&wan);

    // Assert
    assert_eq!(row, wan_expected());
}

#[test]
fn test_wan_row_empty_lists_keep_empty_arrays_and_null_stats() {
    // Arrange
    let wan = WanStatus {
        status: "Down".to_owned(),
        ifname: None,
        last_change_secs: None,
        ipv4: Vec::new(),
        ipv6: Vec::new(),
        ipv6_prefixes: Vec::new(),
        stats: WanStats::default(),
    };

    // Act
    let row = wan_row(&wan);

    // Assert
    assert_eq!(
        row,
        json!({
            "status": "Down",
            "ifname": null,
            "last_change_secs": null,
            "ipv4": [],
            "ipv6": [],
            "ipv6_prefixes": [],
            "stats": {
                "BytesSent": null,
                "BytesReceived": null,
                "ErrorsSent": null,
                "ErrorsReceived": null,
                "DiscardPacketsSent": null,
                "DiscardPacketsReceived": null,
            },
        })
    );
}

// ---------------------------------------------------------------- fiber

#[test]
fn test_fiber_row_projects_the_oracle_fields() {
    // Arrange — a `get_many` leaf keeps the wire keys.
    let optical = json!({
        "Status": "UP",
        "Alarm": "NO_ALARM",
        "OpticalSignalLevel": -19_800,
        "TransmitOpticalLevel": 3_200,
        "Temperature": 45_000,
        "Voltage": 3_300_000,
        "BIASCurrent": 6_500,
        "OpticalVendorName": "ACME",
        "OpticalPartNumber": "PN-1",
        "LastChange": 120,
    });
    let g988 = json!({
        "GponState": "OPERATION",
        "OnuMode": "ONU",
        "General": {"OltG": {"OltVendorId": "414c434c"}},
        "EquipmentManagement": {
            "OnuG": {"SerialNumber": "SN123"},
            "SoftwareImages": [{"Version": "7631", "IsActive": true, "IsCommitted": true}],
        },
    });

    // Act
    let row = fiber_row(Some(&optical), Some(&g988));

    // Assert
    assert_eq!(
        row,
        json!({
            "status": "UP",
            "alarm": "NO_ALARM",
            "rx_dbm": -19.8,
            "tx_dbm": 3.2,
            "temp_c": 45.0,
            "voltage_v": 3.3,
            "bias_ma": 6.5,
            "vendor": "ACME",
            "part": "PN-1",
            "last_change_s": 120,
            "onu_state": "OPERATION",
            "onu_mode": "ONU",
            "olt_vendor": "ALCL",
            "onu_serial": "SN123",
            "images": [{"version": "v1", "active": true, "committed": true}],
        })
    );
}

#[test]
fn test_fiber_row_absent_module_is_all_null() {
    // Arrange — an absent optical module reads as an empty object.
    let optical = json!({});
    let g988 = json!({});

    // Act
    let row = fiber_row(Some(&optical), Some(&g988));

    // Assert
    assert_eq!(
        row,
        json!({
            "status": null,
            "alarm": null,
            "rx_dbm": null,
            "tx_dbm": null,
            "temp_c": null,
            "voltage_v": null,
            "bias_ma": null,
            "vendor": null,
            "part": null,
            "last_change_s": null,
            "onu_state": null,
            "onu_mode": null,
            "olt_vendor": null,
            "onu_serial": null,
            "images": [],
        })
    );
}

#[test]
fn test_fiber_row_invalid_hex_returns_the_value() {
    // Arrange
    let optical = json!({});
    let g988 = json!({
        "General": {"OltG": {"OltVendorId": "zz"}},
        "EquipmentManagement": {"SoftwareImages": [{"Version": "nothex"}]},
    });

    // Act
    let row = fiber_row(Some(&optical), Some(&g988));

    // Assert
    assert_eq!(row.get("olt_vendor"), Some(&json!("zz")));
    assert_eq!(row.pointer("/images/0/version"), Some(&json!("nothex")));
}

#[test]
fn test_fiber_row_float_voltage_is_null() {
    // Arrange — the oracle accepts an integer only.
    let optical = json!({"Voltage": 3.3});

    // Act
    let row = fiber_row(Some(&optical), None);

    // Assert
    assert_eq!(row.get("voltage_v"), Some(&Value::Null));
}

// ---------------------------------------------------------------- lan

#[test]
fn test_lan_row_projects_the_oracle_fields() {
    // Arrange
    let lan = json!([{
        "IPAddress": "192.168.1.1",
        "SubnetMask": "255.255.255.0",
        "AddressingType": "Static",
    }]);
    let pool = json!({
        "Enable": true,
        "Status": "Enabled",
        "IPInterface": "Device/IP/Interfaces/Interface[IP_BR_LAN]",
        "MinAddress": "192.168.1.10",
        "MaxAddress": "192.168.1.200",
        "SubnetMask": "255.255.255.0",
        "IPRouters": "192.168.1.1",
        "DNSServers": "192.168.1.1",
        "DomainName": "lan",
        "LeaseTime": 86400,
    });
    let dhcp = json!(true);

    // Act
    let row = lan_row(Some(&lan), Some(&pool), Some(&dhcp));

    // Assert
    assert_eq!(
        row,
        json!({
            "ipv4": [{
                "IPAddress": "192.168.1.1",
                "SubnetMask": "255.255.255.0",
                "AddressingType": "Static",
            }],
            "dhcp_server": true,
            "pool": {
                "Enable": true,
                "Status": "Enabled",
                "IPInterface": "Device/IP/Interfaces/Interface[IP_BR_LAN]",
                "MinAddress": "192.168.1.10",
                "MaxAddress": "192.168.1.200",
                "SubnetMask": "255.255.255.0",
                "IPRouters": "192.168.1.1",
                "DNSServers": "192.168.1.1",
                "DomainName": "lan",
                "LeaseTime": 86400,
            },
        })
    );
}

#[test]
fn test_lan_row_single_address_object_is_wrapped() {
    // Arrange — `as_list` wraps one object into a one-row list.
    let lan = json!({"IPAddress": "192.168.1.1", "SubnetMask": "255.255.255.0"});

    // Act
    let row = lan_row(Some(&lan), None, None);

    // Assert
    assert_eq!(
        row.pointer("/ipv4/0/IPAddress"),
        Some(&json!("192.168.1.1"))
    );
}

#[test]
fn test_lan_row_absent_sections_keep_null_fields() {
    // Act
    let row = lan_row(None, None, None);

    // Assert
    assert_eq!(row.get("ipv4"), Some(&json!([])));
    assert_eq!(row.get("dhcp_server"), Some(&Value::Null));
    assert_eq!(row.pointer("/pool/Enable"), Some(&Value::Null));
    assert_eq!(row.pointer("/pool/LeaseTime"), Some(&Value::Null));
}

// ---------------------------------------------------------------- dns

#[test]
fn test_dns_row_projects_hostnames_domains_servers_and_relay() {
    // Arrange — a `get_value_by_xpath` object keeps decamelized keys.
    let dns = json!({
        "client": {
            "host_name": "router",
            "local_domains": "lan",
            "servers": [{
                "alias": "Cloudflare",
                "enable": true,
                "status": "Enabled",
                "dns_server": "1.1.1.1",
                "type": "Static",
            }],
        },
        "relay": {"enable": false, "status": "Disabled", "forwarded_queries": 0},
    });

    // Act
    let row = dns_row(&dns);

    // Assert
    assert_eq!(
        row,
        json!({
            "hostnames": "router",
            "local_domains": "lan",
            "servers": [{
                "Alias": "Cloudflare",
                "Enable": true,
                "Status": "Enabled",
                "DNSServer": "1.1.1.1",
                "Type": "Static",
            }],
            "relay": {"enable": false, "status": "Disabled", "forwarded_queries": 0},
        })
    );
}

#[test]
fn test_dns_row_absent_sections_keep_empty_lists_and_object() {
    // Arrange
    let dns = json!({});

    // Act
    let row = dns_row(&dns);

    // Assert
    assert_eq!(
        row,
        json!({"hostnames": null, "local_domains": null, "servers": [], "relay": {}})
    );
}

// ---------------------------------------------------------------- voice

#[test]
fn test_voice_row_projects_lines_and_ports() {
    // Arrange
    let voice = json!([{
        "voice_profiles": [{
            "lines": [
                {
                    "uid": 1,
                    "enable": true,
                    "status": "Up",
                    "directory_number": "+4155",
                    "call_state": "Idle",
                },
                {"uid": 2, "status": "Down"},
            ],
        }],
        "phy_interfaces": [{
            "alias": "FXS1",
            "phy_interface_type": "FXS",
            "status": "Up",
            "description": "Phone 1",
        }],
    }]);

    // Act
    let row = voice_row(&voice);

    // Assert
    assert_eq!(
        row,
        json!({
            "lines": [
                {
                    "uid": 1,
                    "Enable": true,
                    "Status": "Up",
                    "DirectoryNumber": "+4155",
                    "CallState": "Idle",
                },
                {"uid": 2, "Status": "Down"},
            ],
            "ports": [{
                "Alias": "FXS1",
                "PhyInterfaceType": "FXS",
                "Status": "Up",
                "Description": "Phone 1",
            }],
        })
    );
}

#[test]
fn test_voice_row_without_profiles_is_empty() {
    // Arrange
    let voice = json!([{"phy_interfaces": []}]);

    // Act
    let row = voice_row(&voice);

    // Assert
    assert_eq!(row, json!({"lines": [], "ports": []}));
}

// ---------------------------------------------------------------- helpers

#[test]
fn test_scalars_drops_objects_and_arrays() {
    // Arrange
    let value = json!({"a": 1, "b": {"c": 2}, "d": [1], "e": null});

    // Act
    let row = scalars(&value);

    // Assert
    assert_eq!(Value::Object(row), json!({"a": 1, "e": null}));
}

#[test]
fn test_scalars_non_object_is_empty() {
    // Arrange
    let value = json!([1, 2]);

    // Act
    let row = scalars(&value);

    // Assert
    assert_eq!(Value::Object(row), json!({}));
}

#[test]
fn test_is_truthy_follows_python_truthiness() {
    // Arrange
    let empty_array = json!([]);
    let empty_object = json!({});
    let empty_string = json!("");
    let zero = json!(0);

    // Act and Assert
    assert!(!is_truthy(&Value::Null));
    assert!(!is_truthy(&json!(false)));
    assert!(is_truthy(&json!(true)));
    assert!(!is_truthy(&zero));
    assert!(is_truthy(&json!(1)));
    assert!(!is_truthy(&empty_string));
    assert!(is_truthy(&json!("x")));
    assert!(!is_truthy(&empty_array));
    assert!(is_truthy(&json!([1])));
    assert!(!is_truthy(&empty_object));
    assert!(is_truthy(&json!({"a": 1})));
}

#[test]
fn test_list_treats_null_and_absent_as_empty() {
    // Arrange
    let single = json!({"a": 1});

    // Act and Assert
    assert_eq!(list(None), Vec::<&Value>::new());
    assert_eq!(list(Some(&Value::Null)), Vec::<&Value>::new());
    assert_eq!(list(Some(&single)).len(), 1);
}

#[test]
fn test_reference_tail_requires_a_bracketed_suffix() {
    // Act and Assert
    assert_eq!(
        reference_tail(&json!("Device/Hosts/Hosts/Host[AA:BB:CC]")),
        "AA:BB:CC"
    );
    assert_eq!(reference_tail(&json!("Device/Hosts/Hosts")), "");
    assert_eq!(reference_tail(&json!(7)), "");
    assert_eq!(reference_tail(&json!("X[Alias=\"a b\"]")), "a b");
    assert_eq!(reference_tail(&json!("X[tail]extra")), "");
}

#[test]
fn test_unwrap_single_unwraps_one_key() {
    // Arrange
    let value = json!({"DNS": {"enable": true}});

    // Act
    let unwrapped = unwrap_single(value);

    // Assert
    assert_eq!(unwrapped, json!({"enable": true}));
}

#[test]
fn test_unwrap_single_keeps_a_multi_key_object() {
    // Arrange
    let value = json!({"a": 1, "b": 2});

    // Act
    let unwrapped = unwrap_single(value.clone());

    // Assert
    assert_eq!(unwrapped, value);
}

#[test]
fn test_unwrap_single_keeps_a_list() {
    // Arrange
    let value = json!([1, 2]);

    // Act
    let unwrapped = unwrap_single(value.clone());

    // Assert
    assert_eq!(unwrapped, value);
}

// ---------------------------------------------------------------- leds

#[test]
fn test_leds_row_projects_power_saving_and_mode() {
    // Arrange
    let power_saving = json!(false);
    let mode = json!("Auto");

    // Act
    let row = leds_row(Some(&power_saving), Some(&mode));

    // Assert
    assert_eq!(row, json!({"power_saving": false, "mode": "Auto"}));
}

#[test]
fn test_leds_row_absent_values_are_null() {
    // Act
    let row = leds_row(None, None);

    // Assert
    assert_eq!(row, json!({"power_saving": null, "mode": null}));
}

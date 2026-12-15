// SPDX-License-Identifier: MIT

//! Unit tests for the CLI read-leaf row builders and the write helpers.
//!
//! Each builder mirrors one oracle projection. A `get_many` leaf keeps the
//! wire keys, because the client does not decamelize that path; a
//! `get_value_by_xpath` leaf receives decamelized keys. The write tests cover
//! the value parser and the destructive gate without any HTTP request.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sagemcom_api::{
    Action, ActionOutcome, ApiError, Device, RouterError, WanIpv4Address, WanIpv6Address,
    WanIpv6Prefix, WanStats, WanStatus, WireError,
};
use serde_json::{Value, json};

use super::{
    DdnsSetOptions, DhcpSetOptions, DiagProbe, DnsSetOptions, FirewallSetOptions, GUARDED_METHODS,
    MacFilterOptions, PortfwAddOptions, PreviewSecrets, RPC_GUARDED_METHODS, TimeSetOptions,
    WifiRadioSetOptions, WifiSetOptions, WifiSteeringOptions, WriteGate, WriteKind, accounts_rows,
    action_error, action_method, apply_tail, arp_rows, band_steering_row,
    band_steering_set_actions, command_row, command_rows_in, daemon_reboot_preview, ddns_row,
    ddns_set_actions, describe_row, dhcp_lease_rows, dhcp_reservation_rows, dhcp_set_actions,
    diag_ping_parameters, diag_rpc_action, diag_traceroute_parameters, dmz_off_actions, dmz_row,
    dmz_set_actions, dns_row, dns_set_actions, extension_channel_value, factory_reset_action,
    fiber_row, find_reservation, firewall_interface_uid, firewall_ping_action, firewall_row,
    firewall_set_actions, guard_interval_value, host_ipv4, host_leaf_action, host_phys_address,
    host_row, host_uid, hosts_read_options, info_row, interface_reference, interface_uid_xpath,
    is_ipv4_literal, is_truthy, lan_row, leds_row, leds_set_action, list, mac_filter_actions,
    mac_filter_current_addresses, mac_filter_row, mac_for_reservation, multi_value,
    next_portfw_number, normalize_mac, outcome_row, parse_batch_actions, parse_int, parse_kv,
    parse_port_range, parse_uint, parse_value, password_action, pm_row, portfw_rows, portfw_rule,
    portfw_uid_actions, preamble_value, python_str, quote_predicate, radio_advanced_row,
    radio_set_actions, raw_host_rows, reboot_action, redact_log_text, redact_xpath_secrets,
    reference_tail, require_daemon_object, reservation_xpath, reserve_action, resolve_host,
    resolve_wifi, run_paths, scalars, static_addresses_xpath, status_row, summarize,
    time_set_actions, unwrap_single, upnp_off_actions, upnp_on_actions, upnp_row, voice_row,
    wait_for_socket_gone, wan_row, wifi_client_rows, wifi_identity, wifi_radio_rows, wifi_rows,
    wifi_set_actions, wire_hosts, write_gate, write_payload, write_private_file,
};
use crate::cli::{CliError, ValueKind};
use crate::daemon_client::DaemonError;

/// Build one `get_many` result from named values.
fn named(pairs: &[(&str, Value)]) -> Vec<(String, Option<Value>)> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), Some(value.clone())))
        .collect()
}

#[test]
fn test_daemon_object_object_passes() {
    // Act
    let value = require_daemon_object(json!({"uptime_secs": 1}));

    // Assert
    assert_eq!(value, Ok(json!({"uptime_secs": 1})));
}

#[test]
fn test_daemon_object_scalar_is_malformed() {
    // Act
    let value = require_daemon_object(json!(1));

    // Assert
    assert_eq!(value, Err(CliError::Daemon(DaemonError::Malformed)));
}

#[test]
fn test_daemon_object_array_is_malformed() {
    // Act
    let value = require_daemon_object(json!([]));

    // Assert
    assert_eq!(value, Err(CliError::Daemon(DaemonError::Malformed)));
}

#[test]
fn test_daemon_reboot_preview_shape() {
    // Act
    let preview = daemon_reboot_preview();

    // Assert
    assert_eq!(
        preview,
        json!({
            "dry_run": true,
            "request": {
                "method": "POST",
                "path": "/v1/reboot",
                "body": {"confirm": true}
            }
        })
    );
}

// --------------------------------------------------- daemon stop socket wait

/// Return one unique temporary socket path for the stop wait.
fn stop_socket_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "sagemcom-cli-stop-{name}-{}.sock",
        std::process::id()
    ))
}

#[tokio::test]
async fn test_wait_for_socket_gone_true_when_removed() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a thread removes the path while the waiter polls.
    let path = stop_socket_path("removed");
    std::fs::write(&path, b"socket")?;
    let remover = path.clone();
    let handle = std::thread::spawn(move || std::fs::remove_file(remover));

    // Act
    let gone = wait_for_socket_gone(&path, Duration::from_secs(1)).await;
    handle.join().map_err(|_| "the remover thread panicked")??;

    // Assert
    assert!(gone);
    assert!(!path.exists());
    Ok(())
}

#[tokio::test]
async fn test_wait_for_socket_gone_false_at_cap() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a path that stays present reaches the cap.
    let path = stop_socket_path("stays");
    std::fs::write(&path, b"socket")?;

    // Act
    let gone = wait_for_socket_gone(&path, Duration::from_millis(30)).await;

    // Assert
    assert!(!gone);
    std::fs::remove_file(&path)?;
    Ok(())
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

#[test]
fn test_hosts_read_options_asks_for_the_interface_capability() {
    // Act — the oracle asks for `capability-flags.interface` (`cli.py:594-598`).
    let options = hosts_read_options();

    // Assert
    assert_eq!(options, json!({"capability-flags": {"interface": true}}));
}

#[test]
fn test_raw_host_rows_default_keeps_only_active() {
    // Arrange
    let hosts = json!([
        {"uid": 1, "Active": true},
        {"uid": 2, "Active": false},
    ]);

    // Act
    let rows = raw_host_rows(&hosts, false);

    // Assert
    assert_eq!(rows, vec![json!({"uid": 1, "Active": true})]);
}

#[test]
fn test_raw_host_rows_all_keeps_inactive() {
    // Arrange
    let hosts = json!([
        {"uid": 1, "Active": true},
        {"uid": 2, "Active": false},
    ]);

    // Act
    let rows = raw_host_rows(&hosts, true);

    // Assert
    assert_eq!(
        rows,
        vec![
            json!({"uid": 1, "Active": true}),
            json!({"uid": 2, "Active": false}),
        ]
    );
}

#[test]
fn test_raw_host_rows_absent_active_is_excluded() {
    // Arrange — the oracle treats a missing `Active` as falsey (`cli.py:597`).
    let hosts = json!([{"uid": 3}]);

    // Act
    let rows = raw_host_rows(&hosts, false);

    // Assert
    assert_eq!(rows, Vec::<Value>::new());
}

#[test]
fn test_wire_hosts_decamelizes_the_wire_keys() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the raw host list stays wire-keyed until resolution.
    let hosts = json!([{
        "uid": 1,
        "UserFriendlyName": "laptop",
        "HostName": "laptop-host",
        "IPAddress": "192.0.2.10",
        "PhysAddress": "AA:BB:CC:00:00:01",
        "Active": true,
    }]);

    // Act
    let devices = wire_hosts(&hosts)?;

    // Assert
    assert_eq!(devices.len(), 1);
    let host = devices.first().ok_or("one host")?;
    assert_eq!(host.uid, Some(1));
    assert_eq!(host.user_friendly_name.as_deref(), Some("laptop"));
    assert_eq!(host.ip_address.as_deref(), Some("192.0.2.10"));
    assert_eq!(host.active, Some(true));
    Ok(())
}

#[test]
fn test_wire_hosts_invalid_active_is_a_protocol_error() {
    // Arrange — a non-boolean `Active` cannot become a `Device`.
    let hosts = json!([{"uid": 1, "Active": "yes"}]);

    // Act
    let result = wire_hosts(&hosts);

    // Assert
    assert!(matches!(result, Err(CliError::Api(ApiError::Protocol(_)))));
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
    // Arrange — a raw `get_many` leaf keeps the wire keys.
    let info = json!({
        "ModelName": "FAST3896",
        "SoftwareVersion": "sw1.2.3",
        "MemoryStatus": {"Total": 200, "Available": 50},
        "ProcessStatus": {"CPUUsage": 12},
        "TemperatureStatus": {"TemperatureSensors": [{"Value": 42}]},
        "Logging": {"LogLevel": 4},
    });

    // Act
    let row = info_row(&info, false);

    // Assert
    assert_eq!(
        row,
        json!({
            "ModelName": "FAST3896",
            "SoftwareVersion": "sw1.2.3",
            "MemoryStatus": {"Total": 200, "Available": 50},
            "CPUUsage": 12,
            "Temperatures": [42],
        })
    );
}

#[test]
fn test_info_row_without_processes_omits_the_process_table() {
    // Arrange — the aggregate always carries `Processes`.
    let info = json!({
        "ProcessStatus": {
            "Processes": [{"PID": 11, "Command": "xmo", "Size": 100, "CPUTime": 7, "State": "Running"}]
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
        "ProcessStatus": {
            "CPUUsage": 12,
            "Processes": [
                {"PID": 11, "Command": "xmo", "Size": 100, "CPUTime": 7, "State": "Running"},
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
    let info = json!({"ModelName": "FAST3896"});

    // Act
    let row = info_row(&info, true);

    // Assert
    assert_eq!(
        row,
        json!({
            "ModelName": "FAST3896",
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
        "link_up_s": 88_255,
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
            "link_up_s": null,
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
fn test_fiber_row_absent_module_is_an_empty_object() {
    // Arrange — an absent optical module renders nothing (`cli.py:920-957`).
    // Act
    let row = fiber_row(None, Some(&json!({"GponState": "OPERATION"})));

    // Assert
    assert_eq!(row, json!({}));
}

#[test]
fn test_fiber_row_null_module_is_an_empty_object() {
    // Arrange — a present null value is still no module.
    // Act
    let row = fiber_row(Some(&Value::Null), None);

    // Assert
    assert_eq!(row, json!({}));
}

#[test]
fn test_fiber_row_non_object_module_projects_null_fields() {
    // Arrange — a scalar is not a module object.
    let optical = json!("up");

    // Act
    let row = fiber_row(Some(&optical), None);

    // Assert
    assert_eq!(row.get("status"), Some(&Value::Null));
}

#[test]
fn test_fiber_row_empty_optical_object_is_an_empty_object() {
    // Arrange — a module that reports no field is the same as no module.
    let optical = json!({});
    let g988 = json!({});

    // Act
    let row = fiber_row(Some(&optical), Some(&g988));

    // Assert — the all-null object is not emitted.
    assert_eq!(row, json!({}));
}

#[test]
fn test_fiber_row_invalid_hex_returns_the_value() {
    // Arrange — a present optical module keeps its G.988 companions.
    let optical = json!({"Status": "UP"});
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
    // Arrange — a raw `get_many` leaf keeps the wire keys.
    let dns = json!({
        "Client": {
            "HostName": "router",
            "LocalDomains": "lan",
            "Servers": [{
                "Alias": "Cloudflare",
                "Enable": true,
                "Status": "Enabled",
                "DNSServer": "1.1.1.1",
                "Type": "Static",
            }],
        },
        "Relay": {
            "Enable": false,
            "Status": "Disabled",
            "ForwardedQueries": 0,
            "Forwardings": {
                "Forwarding": [{
                    "uid": 1,
                    "DNSServer": "9.9.9.9",
                    "Enable": true,
                }],
            },
        },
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
            "relay": {"Enable": false, "Status": "Disabled", "ForwardedQueries": 0},
            "forwardings": [{
                "uid": 1,
                "server": "9.9.9.9",
                "enable": true,
            }],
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
        json!({
            "hostnames": null,
            "local_domains": null,
            "servers": [],
            "relay": {},
            "forwardings": [],
        })
    );
}

#[test]
fn test_dns_row_forwardings_accept_lowercase_fields_and_direct_list() {
    // Arrange — accept the decamelized spelling and a bare Forwarding array.
    let dns = json!({
        "Relay": {
            "Forwardings": [{
                "uid": 3,
                "dns_server": "1.1.1.1",
                "enable": true,
            }],
        },
    });

    // Act
    let row = dns_row(&dns);

    // Assert
    assert_eq!(
        row.get("forwardings"),
        Some(&json!([{
            "uid": 3,
            "server": "1.1.1.1",
            "enable": true,
        }]))
    );
}

#[test]
fn test_dns_row_forwardings_accept_direct_forwarding_object() {
    // Arrange — one Forwarding object without its container.
    let dns = json!({
        "Relay": {
            "Forwardings": {
                "Forwarding": {
                    "uid": 4,
                    "DNSServer": "",
                    "Enable": false,
                },
            },
        },
    });

    // Act
    let row = dns_row(&dns);

    // Assert
    assert_eq!(
        row.get("forwardings"),
        Some(&json!([{
            "uid": 4,
            "server": "",
            "enable": false,
        }]))
    );
}

#[test]
fn test_dns_row_forwardings_direct_entry_object_is_one_row() {
    // Arrange — a single entry object without the Forwarding key.
    let dns = json!({
        "Relay": {
            "Forwardings": {
                "uid": 5,
                "DNSServer": "8.8.8.8",
                "Enable": false,
            },
        },
    });

    // Act
    let row = dns_row(&dns);

    // Assert
    assert_eq!(
        row.get("forwardings"),
        Some(&json!([{
            "uid": 5,
            "server": "8.8.8.8",
            "enable": false,
        }]))
    );
}

#[test]
fn test_dns_row_forwardings_empty_object_is_empty() {
    // Arrange
    let dns = json!({"Relay": {"Forwardings": {}}});

    // Act
    let row = dns_row(&dns);

    // Assert
    assert_eq!(row.get("forwardings"), Some(&json!([])));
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

// ---------------------------------------------------------------- host resolver

/// Build one host with the identity fields that the resolver reads.
#[expect(
    clippy::too_many_arguments,
    reason = "the fixture names the four identity fields under test"
)]
fn resolver_host(uid: i64, phys_address: &str, ip_address: &str, active: bool) -> Device {
    Device {
        uid: Some(uid),
        phys_address: Some(phys_address.to_owned()),
        ip_address: Some(ip_address.to_owned()),
        active: Some(active),
        ..Device::default()
    }
}

#[test]
fn test_resolve_host_uid_matches_a_digit_identifier() {
    // Arrange
    let hosts = vec![
        resolver_host(1, "AA:BB:CC:00:00:01", "192.0.2.10", true),
        resolver_host(2, "AA:BB:CC:00:00:02", "192.0.2.11", true),
    ];

    // Act
    let resolved = resolve_host("2", &hosts);

    // Assert
    assert_eq!(resolved, Ok(&hosts[1]));
}

#[test]
fn test_resolve_host_strips_surrounding_whitespace() {
    // Arrange
    let hosts = vec![resolver_host(1, "AA:BB:CC:00:00:01", "192.0.2.10", true)];

    // Act
    let resolved = resolve_host("  1  ", &hosts);

    // Assert
    assert_eq!(resolved, Ok(&hosts[0]));
}

#[test]
fn test_resolve_host_non_digit_identifier_skips_the_uid_match() {
    // Arrange — `1a` is not a uid, so no predicate matches.
    let hosts = vec![resolver_host(1, "AA:BB:CC:00:00:01", "192.0.2.10", true)];

    // Act
    let resolved = resolve_host("1a", &hosts);

    // Assert
    assert!(matches!(resolved, Err(CliError::NotFound { .. })));
}

#[test]
fn test_resolve_host_mac_is_case_insensitive_and_accepts_dashes() {
    // Arrange — `mac_norm` lower-cases and replaces `-` with `:` (`cli.py:201`).
    let hosts = vec![resolver_host(1, "AA:BB:CC:00:00:01", "192.0.2.10", true)];

    // Act
    let resolved = resolve_host("aa-bb-cc-00-00-01", &hosts);

    // Assert
    assert_eq!(resolved, Ok(&hosts[0]));
}

#[test]
fn test_resolve_host_ip_matches() {
    // Arrange
    let hosts = vec![
        resolver_host(1, "AA:BB:CC:00:00:01", "192.0.2.10", true),
        resolver_host(2, "AA:BB:CC:00:00:02", "192.0.2.11", true),
    ];

    // Act
    let resolved = resolve_host("192.0.2.11", &hosts);

    // Assert
    assert_eq!(resolved, Ok(&hosts[1]));
}

#[test]
fn test_resolve_host_friendly_name_is_case_insensitive() {
    // Arrange — the display name is the friendly name (`cli.py:492-497`).
    let mut hosts = vec![resolver_host(1, "AA:BB:CC:00:00:01", "192.0.2.10", true)];
    hosts[0].user_friendly_name = Some("Laptop".to_owned());
    hosts[0].host_name = Some(json!("printer"));
    let expected = hosts.clone();

    // Act
    let resolved = resolve_host("laptop", &hosts);

    // Assert
    assert_eq!(resolved, Ok(&expected[0]));
}

#[test]
fn test_resolve_host_host_name_matches_when_it_differs_from_the_display_name() {
    // Arrange — only the fifth predicate reads `HostName` (`cli.py:610`).
    let mut hosts = vec![resolver_host(1, "AA:BB:CC:00:00:01", "192.0.2.10", true)];
    hosts[0].user_friendly_name = Some("laptop".to_owned());
    hosts[0].host_name = Some(json!("printer"));
    let expected = hosts.clone();

    // Act
    let resolved = resolve_host("printer", &hosts);

    // Assert
    assert_eq!(resolved, Ok(&expected[0]));
}

#[test]
fn test_resolve_host_prefers_the_active_host() {
    // Arrange — the oracle sorts a match with the active host first (`cli.py:611-613`).
    let hosts = vec![
        resolver_host(1, "AA:BB:CC:00:00:01", "192.0.2.10", false),
        resolver_host(2, "AA:BB:CC:00:00:02", "192.0.2.10", true),
    ];

    // Act
    let resolved = resolve_host("192.0.2.10", &hosts);

    // Assert
    assert_eq!(resolved, Ok(&hosts[1]));
}

#[test]
fn test_resolve_host_precedence_prefers_the_uid_match() {
    // Arrange — `7` matches uid 7 and, separately, a friendly name on uid 9.
    let mut hosts = vec![
        resolver_host(7, "AA:BB:CC:00:00:07", "192.0.2.7", true),
        resolver_host(9, "AA:BB:CC:00:00:09", "192.0.2.9", true),
    ];
    hosts[0].user_friendly_name = Some("seven".to_owned());
    hosts[1].user_friendly_name = Some("7".to_owned());

    // Act
    let resolved = resolve_host("7", &hosts);

    // Assert
    assert_eq!(resolved, Ok(&hosts[0]));
}

#[test]
fn test_resolve_host_miss_returns_not_found() {
    // Arrange
    let hosts = vec![resolver_host(1, "AA:BB:CC:00:00:01", "192.0.2.10", true)];

    // Act
    let error = resolve_host("nobody", &hosts).err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::NotFound {
            what: "host".to_owned(),
            ident: "nobody".to_owned(),
        })
    );
}

#[test]
fn test_resolve_host_miss_exits_seven() {
    // Arrange
    let hosts = vec![resolver_host(1, "AA:BB:CC:00:00:01", "192.0.2.10", true)];

    // Act
    let code = resolve_host("nobody", &hosts)
        .err()
        .map(|error| error.exit_code());

    // Assert
    assert_eq!(code, Some(7));
}

// ---------------------------------------------------------------- wifi

/// Build the SSID table of the full Wi-Fi join.
fn wifi_ssid_values() -> Value {
    json!([
        {
            "Alias": "WL_PRIV_5G",
            "SSID": "home-5g",
            "Enable": true,
            "Status": "UP",
            "LowerLayers": "Device/WiFi/Radios/Radio[RADIO5G]",
            "BSSID": "AA:BB:CC:DD:EE:01",
        },
        {
            "Alias": "WL_GUEST",
            "SSID": "guest",
            "Enable": false,
            "Status": "Down",
            "LowerLayers": "Device/WiFi/Radios/Radio[RADIO2G4]",
        },
    ])
}

/// Build the access-point table of the full Wi-Fi join.
fn wifi_ap_values() -> Value {
    json!([
        {
            "Alias": "PRIV1",
            "SSIDReference": "Device/WiFi/SSIDs/SSID[Alias=\"WL_PRIV_5G\"]",
            "SSIDAdvertisementEnabled": false,
            "Security": {"ModeEnabled": "WPA2_PERSONAL", "KeyPassphrase": "pass"},
            "AssociatedDevices": [{"Active": true}, {"Active": false}, {"Active": true}],
        },
        {
            "Alias": "GUEST1",
            "SSIDReference": "Device/WiFi/SSIDs/SSID[Alias=\"WL_GUEST\"]",
            "Security": {"ModeEnabled": "NONE", "KeyPassphrase": ""},
            "AssociatedDevices": [],
        },
    ])
}

/// Build the radio table of the full Wi-Fi join.
fn wifi_radio_values() -> Value {
    json!([
        {
            "Alias": "RADIO5G",
            "OperatingFrequencyBand": "5GHz",
            "Channel": 36,
            "OperatingChannelBandwidth": "80MHz",
        },
        {
            "Alias": "RADIO2G4",
            "OperatingFrequencyBand": "2.4GHz",
            "Channel": 6,
            "OperatingChannelBandwidth": "20MHz",
        },
    ])
}

/// Build the `get_many` values of the full Wi-Fi join.
fn wifi_values() -> Vec<(String, Option<Value>)> {
    named(&[
        ("ssids", wifi_ssid_values()),
        ("aps", wifi_ap_values()),
        ("radios", wifi_radio_values()),
    ])
}

#[test]
fn test_wifi_rows_projects_the_oracle_fields() {
    // Arrange
    let values = wifi_values();

    // Act
    let rows = wifi_rows(&values);

    // Assert
    assert_eq!(
        Value::Array(rows),
        json!([
            {
                "alias": "WL_PRIV_5G",
                "ap": "PRIV1",
                "radio": "RADIO5G",
                "band": "5GHz",
                "ssid": "home-5g",
                "enabled": true,
                "status": "UP",
                "hidden": true,
                "security": "WPA2_PERSONAL",
                "password": "pass",
                "channel": 36,
                "bandwidth": "80MHz",
                "clients": 2,
                "bssid": "AA:BB:CC:DD:EE:01",
            },
            {
                "alias": "WL_GUEST",
                "ap": "GUEST1",
                "radio": "RADIO2G4",
                "band": "2.4GHz",
                "ssid": "guest",
                "enabled": false,
                "status": "Down",
                "hidden": false,
                "security": "NONE",
                "password": "",
                "channel": 6,
                "bandwidth": "20MHz",
                "clients": 0,
                "bssid": null,
            },
        ])
    );
}

#[test]
fn test_wifi_rows_missing_radio_omits_the_radio_fields() {
    // Arrange — `RADIO_ABSENT` is not in the radio table, so no radio is invented.
    let values = named(&[
        (
            "ssids",
            json!([{
                "Alias": "A",
                "SSID": "x",
                "LowerLayers": "Device/WiFi/Radios/Radio[RADIO_ABSENT]",
            }]),
        ),
        (
            "aps",
            json!([{
                "Alias": "P",
                "SSIDReference": "Device/WiFi/SSIDs/SSID[Alias=\"A\"]",
                "SSIDAdvertisementEnabled": true,
                "AssociatedDevices": [],
            }]),
        ),
        ("radios", json!([])),
    ]);

    // Act
    let rows = wifi_rows(&values);

    // Assert — the four radio keys are absent, not null.
    assert_eq!(
        Value::Array(rows),
        json!([{
            "alias": "A",
            "ap": "P",
            "ssid": "x",
            "enabled": null,
            "status": null,
            "hidden": false,
            "security": null,
            "password": null,
            "clients": 0,
            "bssid": null,
        }])
    );
}

#[test]
fn test_wifi_rows_absent_advertisement_flag_is_not_hidden() {
    // Arrange — the oracle default is `True`, so an absent flag is visible.
    let values = named(&[
        ("ssids", json!([{"Alias": "A"}])),
        ("aps", json!([{"Alias": "P", "SSIDReference": "SSID[A]"}])),
        ("radios", json!([])),
    ]);

    // Act
    let rows = wifi_rows(&values);

    // Assert
    assert_eq!(rows[0].get("hidden"), Some(&json!(false)));
}

#[test]
fn test_wifi_rows_false_advertisement_flag_is_hidden() {
    // Arrange
    let values = named(&[
        ("ssids", json!([{"Alias": "A"}])),
        (
            "aps",
            json!([{"Alias": "P", "SSIDReference": "SSID[A]", "SSIDAdvertisementEnabled": false}]),
        ),
        ("radios", json!([])),
    ]);

    // Act
    let rows = wifi_rows(&values);

    // Assert
    assert_eq!(rows[0].get("hidden"), Some(&json!(true)));
}

#[test]
fn test_resolve_wifi_matches_the_alias_case_insensitively() {
    // Arrange
    let rows = wifi_rows(&wifi_values());

    // Act
    let resolved = resolve_wifi("wl_priv_5g", &rows);

    // Assert
    assert_eq!(resolved, Ok(rows[0].clone()));
}

#[test]
fn test_resolve_wifi_matches_the_access_point_alias() {
    // Arrange
    let rows = wifi_rows(&wifi_values());

    // Act
    let resolved = resolve_wifi("guest1", &rows);

    // Assert
    assert_eq!(resolved, Ok(rows[1].clone()));
}

#[test]
fn test_resolve_wifi_matches_the_ssid_name() {
    // Arrange
    let rows = wifi_rows(&wifi_values());

    // Act
    let resolved = resolve_wifi("HOME-5G", &rows);

    // Assert
    assert_eq!(resolved, Ok(rows[0].clone()));
}

#[test]
fn test_wifi_identity_returns_the_alias() {
    // Arrange
    let row = json!({"alias": "WL_PRIV_5G"});

    // Act
    let alias = wifi_identity(&row, "alias", "alias");

    // Assert
    assert_eq!(alias, Ok("WL_PRIV_5G"));
}

#[test]
fn test_wifi_identity_missing_is_a_protocol_error() {
    // Arrange — a null field is the projected sentinel, not an alias.
    let row = json!({"alias": null});

    // Act
    let error = wifi_identity(&row, "alias", "alias").err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::Api(ApiError::Protocol(
            "wifi network has no alias".to_owned()
        )))
    );
}

#[test]
fn test_wifi_identity_empty_is_a_protocol_error() {
    // Arrange — an empty string is the other sentinel boundary.
    let row = json!({"ap": ""});

    // Act
    let error = wifi_identity(&row, "ap", "access-point alias").err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::Api(ApiError::Protocol(
            "wifi network has no access-point alias".to_owned()
        )))
    );
}

#[test]
fn test_resolve_wifi_miss_returns_not_found() {
    // Arrange
    let rows = wifi_rows(&wifi_values());

    // Act
    let error = resolve_wifi("nope", &rows).err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::NotFound {
            what: "wifi network".to_owned(),
            ident: "nope".to_owned(),
        })
    );
}

#[test]
fn test_wifi_radio_rows_keeps_only_present_keys() {
    // Arrange
    let radios = json!([
        {"Alias": "RADIO5G", "Enable": true, "Channel": 36, "PossibleChannels": "1-165"},
        {"Status": "Down"},
    ]);

    // Act
    let rows = wifi_radio_rows(&radios);

    // Assert
    assert_eq!(
        Value::Array(rows),
        json!([
            {"Alias": "RADIO5G", "Enable": true, "Channel": 36, "PossibleChannels": "1-165"},
            {"Status": "Down"},
        ])
    );
}

/// Build the `get_many` values of the full Wi-Fi client join.
fn wifi_client_values() -> Vec<(String, Option<Value>)> {
    named(&[
        (
            "aps",
            json!([{
                "Alias": "PRIV1",
                "SSIDReference": "Device/WiFi/SSIDs/SSID[Alias=\"WL_PRIV_5G\"]",
                "AssociatedDevices": [
                    {
                        "MACAddress": "AA:BB:CC:00:00:01",
                        "IPAddress": "192.0.2.10",
                        "Active": true,
                        "SignalStrength": -55,
                        "LastDataDownlinkRate": 866_000,
                        "LastDataUplinkRate": 433_000,
                        "OperatingStandard": "802.11ax",
                    },
                    {"MACAddress": "AA:BB:CC:00:00:02", "Active": false, "SignalStrength": -70},
                ],
            }]),
        ),
        (
            "hosts",
            json!([
                {
                    "PhysAddress": "AA:BB:CC:00:00:01",
                    "UserFriendlyName": "laptop",
                    "IPAddress": "192.0.2.10",
                },
                {
                    "PhysAddress": "AA:BB:CC:00:00:02",
                    "HostName": "printer",
                    "IPAddress": "192.0.2.11",
                },
            ]),
        ),
        ("ssids", json!([{"Alias": "WL_PRIV_5G", "SSID": "home-5g"}])),
    ])
}

#[test]
fn test_wifi_client_rows_default_keeps_only_active_associations() {
    // Arrange
    let values = wifi_client_values();

    // Act
    let rows = wifi_client_rows(&values, false);

    // Assert
    assert_eq!(
        Value::Array(rows),
        json!([{
            "name": "laptop",
            "mac": "aa:bb:cc:00:00:01",
            "ip": "192.0.2.10",
            "ap": "PRIV1",
            "ssid": "home-5g",
            "signal_dbm": -55,
            "down_kbps": 866_000,
            "up_kbps": 433_000,
            "std": "802.11ax",
            "active": true,
        }])
    );
}

#[test]
fn test_wifi_client_rows_all_includes_inactive_and_uses_the_host_ip() {
    // Arrange
    let values = wifi_client_values();

    // Act
    let rows = wifi_client_rows(&values, true);

    // Assert
    assert_eq!(
        Value::Array(rows),
        json!([
            {
                "name": "laptop",
                "mac": "aa:bb:cc:00:00:01",
                "ip": "192.0.2.10",
                "ap": "PRIV1",
                "ssid": "home-5g",
                "signal_dbm": -55,
                "down_kbps": 866_000,
                "up_kbps": 433_000,
                "std": "802.11ax",
                "active": true,
            },
            {
                "name": "printer",
                "mac": "aa:bb:cc:00:00:02",
                "ip": "192.0.2.11",
                "ap": "PRIV1",
                "ssid": "home-5g",
                "signal_dbm": -70,
                "down_kbps": null,
                "up_kbps": null,
                "std": null,
                "active": false,
            },
        ])
    );
}

#[test]
fn test_wifi_client_rows_unknown_host_has_an_empty_name_and_null_ip() {
    // Arrange
    let values = named(&[
        (
            "aps",
            json!([{
                "Alias": "P",
                "AssociatedDevices": [{"MACAddress": "AA:BB:CC:00:00:03", "Active": true}],
            }]),
        ),
        ("hosts", json!([])),
        ("ssids", json!([])),
    ]);

    // Act
    let rows = wifi_client_rows(&values, false);

    // Assert
    assert_eq!(
        Value::Array(rows),
        json!([{
            "name": "",
            "mac": "aa:bb:cc:00:00:03",
            "ip": null,
            "ap": "P",
            "ssid": null,
            "signal_dbm": null,
            "down_kbps": null,
            "up_kbps": null,
            "std": null,
            "active": true,
        }])
    );
}

// ---------------------------------------------------------------- dhcp

/// Build the `get_many` values of the full DHCP lease join.
fn dhcp_lease_values() -> Vec<(String, Option<Value>)> {
    named(&[
        (
            "clients",
            json!([
                {
                    "Chaddr": "AA:BB:CC:00:00:01",
                    "Active": true,
                    "IPv4Addresses": [{"IPAddress": "192.0.2.10"}],
                },
                {
                    "Chaddr": "AA:BB:CC:00:00:02",
                    "Active": false,
                    "IPv4Addresses": [{"IPAddress": "192.0.2.11"}],
                },
                {"Chaddr": "AA:BB:CC:00:00:03", "Active": true},
            ]),
        ),
        (
            "hosts",
            json!([
                {
                    "PhysAddress": "AA:BB:CC:00:00:01",
                    "UserFriendlyName": "laptop",
                    "LeaseTimeRemaining": 3600,
                },
                {
                    "PhysAddress": "AA:BB:CC:00:00:02",
                    "HostName": "printer",
                    "LeaseTimeRemaining": 0,
                },
            ]),
        ),
    ])
}

#[test]
fn test_dhcp_lease_rows_default_keeps_only_active_leases() {
    // Arrange
    let values = dhcp_lease_values();

    // Act
    let rows = dhcp_lease_rows(&values, false);

    // Assert
    assert_eq!(
        Value::Array(rows),
        json!([
            {
                "name": "laptop",
                "ip": "192.0.2.10",
                "mac": "aa:bb:cc:00:00:01",
                "lease_s": 3600,
                "active": true,
            },
            {
                "name": "",
                "ip": null,
                "mac": "aa:bb:cc:00:00:03",
                "lease_s": null,
                "active": true,
            },
        ])
    );
}

#[test]
fn test_dhcp_lease_rows_all_includes_inactive_leases() {
    // Arrange
    let values = dhcp_lease_values();

    // Act
    let rows = dhcp_lease_rows(&values, true);

    // Assert
    assert_eq!(
        Value::Array(rows),
        json!([
            {
                "name": "laptop",
                "ip": "192.0.2.10",
                "mac": "aa:bb:cc:00:00:01",
                "lease_s": 3600,
                "active": true,
            },
            {
                "name": "printer",
                "ip": "192.0.2.11",
                "mac": "aa:bb:cc:00:00:02",
                "lease_s": 0,
                "active": false,
            },
            {
                "name": "",
                "ip": null,
                "mac": "aa:bb:cc:00:00:03",
                "lease_s": null,
                "active": true,
            },
        ])
    );
}

#[test]
fn test_dhcp_reservation_rows_projects_the_oracle_fields() {
    // Arrange
    let addresses = json!([
        {"Alias": "RES_1", "Chaddr": "AA:BB:CC:00:00:01", "Yiaddr": "192.0.2.50", "Enable": true},
        {"Alias": "RES_2", "Chaddr": "AA:BB:CC:00:00:02", "Yiaddr": "192.0.2.51", "Enable": false},
    ]);

    // Act
    let rows = dhcp_reservation_rows(&addresses);

    // Assert
    assert_eq!(
        Value::Array(rows),
        json!([
            {"alias": "RES_1", "mac": "AA:BB:CC:00:00:01", "ip": "192.0.2.50", "enabled": true},
            {"alias": "RES_2", "mac": "AA:BB:CC:00:00:02", "ip": "192.0.2.51", "enabled": false},
        ])
    );
}

// ---------------------------------------------------------------- port forwarding

#[test]
fn test_pm_row_projects_the_oracle_fields() {
    // Arrange — a port range is rendered as `start-end` (`cli.py:1125-1128`).
    let mapping = json!({
        "uid": 1,
        "Alias": "PORTFW_RULE_1",
        "Description": "web",
        "Enable": true,
        "Status": "Enabled",
        "Protocol": "TCP",
        "ExternalPort": 5000,
        "ExternalPortEndRange": 5010,
        "InternalPort": 5000,
        "InternalClient": "192.0.2.30",
        "RemoteHost": "198.51.100.9",
        "Service": "web",
        "Creator": "WebUI",
    });

    // Act
    let row = pm_row(&mapping);

    // Assert
    assert_eq!(
        row,
        json!({
            "uid": 1,
            "alias": "PORTFW_RULE_1",
            "desc": "web",
            "enabled": true,
            "status": "Enabled",
            "proto": "TCP",
            "ext_port": "5000-5010",
            "int_port": 5000,
            "ip": "192.0.2.30",
            "remote": "198.51.100.9",
            "service": "web",
            "creator": "WebUI",
        })
    );
}

#[test]
fn test_pm_row_range_equal_to_the_start_is_one_port() {
    // Arrange
    let mapping = json!({"uid": 1, "ExternalPort": 443, "ExternalPortEndRange": 443});

    // Act
    let row = pm_row(&mapping);

    // Assert
    assert_eq!(row.get("ext_port"), Some(&json!("443")));
}

#[test]
fn test_pm_row_missing_external_port_is_the_python_none_string() {
    // Arrange — `str(None)` is `"None"` in the oracle (`cli.py:1125`).
    let mapping = json!({"uid": 1});

    // Act
    let row = pm_row(&mapping);

    // Assert
    assert_eq!(row.get("ext_port"), Some(&json!("None")));
}

#[test]
fn test_pm_row_empty_remote_host_is_null() {
    // Arrange
    let mapping = json!({"uid": 1, "RemoteHost": ""});

    // Act
    let row = pm_row(&mapping);

    // Assert
    assert_eq!(row.get("remote"), Some(&Value::Null));
}

/// Build the port-mapping table of the filtering cases.
fn portfw_mappings() -> Value {
    json!([
        {
            "uid": 1,
            "Alias": "PORTFW_RULE_1",
            "Service": "web",
            "Creator": "WebUI",
            "ExternalPort": 443,
            "ExternalPortEndRange": 443,
        },
        {"uid": 2, "Alias": "DMZ", "Service": "DMZ", "Creator": "WebUI", "ExternalPort": 0},
        {"uid": 3, "Alias": "UPNP_1", "Service": "x", "Creator": "UPNP", "ExternalPort": 5000},
        {"uid": 4, "Alias": "HIDDEN_1", "Creator": "HIDDEN", "ExternalPort": 7000},
    ])
}

#[test]
fn test_portfw_rows_default_filters_dmz_upnp_and_hidden() {
    // Arrange
    let mappings = portfw_mappings();

    // Act
    let rows = portfw_rows(&mappings, false);

    // Assert
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get("alias"), Some(&json!("PORTFW_RULE_1")));
}

#[test]
fn test_portfw_rows_all_keeps_every_mapping() {
    // Arrange
    let mappings = portfw_mappings();

    // Act
    let rows = portfw_rows(&mappings, true);

    // Assert
    assert_eq!(rows.len(), 4);
}

// ---------------------------------------------------------------- dmz / firewall / ddns / upnp

#[test]
fn test_dmz_row_projects_the_oracle_fields() {
    // Arrange
    let dmz = json!({
        "Enable": true,
        "Status": "Enabled",
        "InternalClient": "192.0.2.20",
        "InternalMACAddress": "AA:BB:CC:00:00:20",
    });

    // Act
    let row = dmz_row(&dmz);

    // Assert
    assert_eq!(
        row,
        json!({
            "enabled": true,
            "status": "Enabled",
            "ip": "192.0.2.20",
            "mac": "AA:BB:CC:00:00:20",
        })
    );
}

#[test]
fn test_dmz_row_empty_fields_are_null() {
    // Arrange — the oracle applies `or None` to both addresses (`cli.py:1249-1250`).
    let dmz = json!({"InternalClient": "", "InternalMACAddress": ""});

    // Act
    let row = dmz_row(&dmz);

    // Assert
    assert_eq!(
        row,
        json!({"enabled": null, "status": null, "ip": null, "mac": null})
    );
}

#[test]
fn test_firewall_row_projects_the_oracle_fields() {
    // Arrange
    let firewall = json!({
        "Enable": true,
        "Config": "MEDIUM",
        "AdvancedLevel": "LOW",
        "Type": "IPv4",
        "PortScanDetection": true,
        "BlockFragmentedIPPackets": false,
        "Levels": [{"Name": "LOW"}, {"Name": "MEDIUM"}],
        "Interfaces": [{
            "uid": 1,
            "Interface": "Device/IP/Interfaces/Interface[Alias=\"IP_DATA\"]",
            "RespondToPing4": false,
            "RespondToPing6": true,
            "EnableIpSourceCheck": true,
        }],
    });

    // Act
    let row = firewall_row(&firewall);

    // Assert
    assert_eq!(
        row,
        json!({
            "Enable": true,
            "Config": "MEDIUM",
            "AdvancedLevel": "LOW",
            "Type": "IPv4",
            "PortScanDetection": true,
            "BlockFragmentedIPPackets": false,
            "levels": ["LOW", "MEDIUM"],
            "interfaces": [{
                "uid": 1,
                "iface": "IP_DATA",
                "RespondToPing4": false,
                "RespondToPing6": true,
                "EnableIpSourceCheck": true,
            }],
        })
    );
}

#[test]
fn test_firewall_row_missing_lists_are_empty() {
    // Arrange
    let firewall = json!({"Enable": false});

    // Act
    let row = firewall_row(&firewall);

    // Assert
    assert_eq!(row.get("levels"), Some(&json!([])));
    assert_eq!(row.get("interfaces"), Some(&json!([])));
    assert_eq!(row.get("Config"), Some(&Value::Null));
}

#[test]
fn test_ddns_row_projects_clients_and_services() {
    // Arrange
    let ddns = json!({
        "Clients": [{
            "uid": 1,
            "Enable": true,
            "Username": "user",
            "Password": "",
            "LastUpdateStatus": "OK",
            "Hostnames": [{"Name": "home.example"}, {"Name": "x.example"}],
        }],
        "Services": [{"Name": "dyndns"}, {"Name": "noip"}],
    });

    // Act
    let row = ddns_row(&ddns);

    // Assert
    assert_eq!(
        row,
        json!({
            "clients": [{
                "uid": 1,
                "Enable": true,
                "Username": "user",
                "Password": "",
                "LastUpdateStatus": "OK",
                "hostnames": ["home.example", "x.example"],
            }],
            "services": ["dyndns", "noip"],
        })
    );
}

#[test]
fn test_ddns_row_absent_sections_are_empty() {
    // Arrange
    let ddns = json!({});

    // Act
    let row = ddns_row(&ddns);

    // Assert
    assert_eq!(row, json!({"clients": [], "services": []}));
}

#[test]
fn test_upnp_row_projects_device_and_upnp_mappings() {
    // Arrange
    let values = named(&[
        ("dev", json!({"Enable": true, "UPnPIGD": true})),
        (
            "maps",
            json!([
                {
                    "uid": 10,
                    "Alias": "UPNP_1",
                    "Creator": "UPNP",
                    "Service": "x",
                    "ExternalPort": 5000,
                    "ExternalPortEndRange": 5010,
                    "InternalPort": 5000,
                    "InternalClient": "192.0.2.30",
                },
                {"uid": 11, "Alias": "PORTFW_RULE_1", "Creator": "WebUI", "ExternalPort": 443},
            ]),
        ),
    ]);

    // Act
    let row = upnp_row(&values);

    // Assert
    assert_eq!(
        row,
        json!({
            "enabled": true,
            "igd": true,
            "mappings": [{
                "uid": 10,
                "alias": "UPNP_1",
                "desc": null,
                "enabled": null,
                "status": null,
                "proto": null,
                "ext_port": "5000-5010",
                "int_port": 5000,
                "ip": "192.0.2.30",
                "remote": null,
                "service": "x",
                "creator": "UPNP",
            }],
        })
    );
}

#[test]
fn test_upnp_row_absent_device_keeps_nulls_and_no_mappings() {
    // Arrange
    let values = named(&[("dev", json!({})), ("maps", json!([]))]);

    // Act
    let row = upnp_row(&values);

    // Assert
    assert_eq!(row, json!({"enabled": null, "igd": null, "mappings": []}));
}

// ---------------------------------------------------------------- diag / system

#[test]
fn test_arp_rows_project_the_scalar_table_fields() {
    // Arrange — `scalars` drops the nested values (`cli.py:1588-1591`).
    let tables = json!([{
        "Alias": "Br0",
        "IPAddress": "192.0.2.10",
        "PhysAddress": "AA:BB:CC:00:00:01",
        "Nested": {"x": 1},
        "List": [1],
    }]);

    // Act
    let rows = arp_rows(&tables);

    // Assert
    assert_eq!(
        Value::Array(rows),
        json!([{
            "Alias": "Br0",
            "IPAddress": "192.0.2.10",
            "PhysAddress": "AA:BB:CC:00:00:01",
        }])
    );
}

#[test]
fn test_accounts_rows_split_write_and_read_only_functionalities() {
    // Arrange
    let accounts = json!({
        "Profiles": [
            {
                "Name": "admin",
                "Functionalities": [
                    {"Name": "WAN", "WriteAccess": "ENABLED", "ReadAccess": "ENABLED"},
                    {"Name": "LAN", "WriteAccess": "DISABLED", "ReadAccess": "ENABLED"},
                    {"Name": "VOICE", "WriteAccess": "DISABLED", "ReadAccess": "DISABLED"},
                ],
            },
            {
                "Name": "guest",
                "Functionalities": [
                    {"Name": "LAN", "ReadAccess": "ENABLED", "WriteAccess": "DISABLED"},
                ],
            },
        ],
    });

    // Act
    let rows = accounts_rows(&accounts);

    // Assert
    assert_eq!(
        Value::Array(rows),
        json!([
            {"name": "admin", "write": ["WAN"], "read_only": ["LAN"]},
            {"name": "guest", "write": [], "read_only": ["LAN"]},
        ])
    );
}

#[test]
fn test_accounts_rows_sorts_the_functionality_names() {
    // Arrange
    let accounts = json!({
        "Profiles": [{
            "Name": "admin",
            "Functionalities": [
                {"Name": "WAN", "WriteAccess": "ENABLED"},
                {"Name": "LAN", "WriteAccess": "ENABLED"},
                {"Name": "DNS", "ReadAccess": "ENABLED"},
                {"Name": "FIREWALL", "ReadAccess": "ENABLED"},
            ],
        }],
    });

    // Act
    let rows = accounts_rows(&accounts);

    // Assert
    assert_eq!(
        rows[0],
        json!({
            "name": "admin",
            "write": ["LAN", "WAN"],
            "read_only": ["DNS", "FIREWALL"],
        })
    );
}

#[test]
fn test_apply_tail_without_a_limit_returns_the_whole_text() {
    // Arrange
    let text = "a\nb\nc\n";

    // Act
    let result = apply_tail(text, None);

    // Assert
    assert_eq!(result, "a\nb\nc\n");
}

#[test]
fn test_apply_tail_zero_returns_the_whole_text() {
    // Arrange — the oracle guards with `if tail` (`cli.py:1683`).
    let text = "a\nb\nc\n";

    // Act
    let result = apply_tail(text, Some(0));

    // Assert
    assert_eq!(result, "a\nb\nc\n");
}

#[test]
fn test_apply_tail_positive_keeps_the_last_lines() {
    // Arrange
    let text = "a\nb\nc\n";

    // Act
    let result = apply_tail(text, Some(2));

    // Assert
    assert_eq!(result, "b\nc");
}

#[test]
fn test_apply_tail_larger_than_the_text_returns_the_whole_text() {
    // Arrange
    let text = "a\nb\nc\n";

    // Act
    let result = apply_tail(text, Some(10));

    // Assert
    assert_eq!(result, "a\nb\nc");
}

#[test]
fn test_apply_tail_negative_drops_the_first_lines() {
    // Arrange — Python's `[-(-n):]` drops the first `n` lines.
    let text = "a\nb\nc\n";

    // Act
    let result = apply_tail(text, Some(-1));

    // Assert
    assert_eq!(result, "b\nc");
}

#[test]
fn test_redact_log_text_redacts_a_secret_key_value() {
    // Arrange — the line reuses the pipeline's key-suffix redaction.
    let text = "boot ok\npassword=x\n";

    // Act
    let result = redact_log_text(text);

    // Assert
    assert_eq!(result, "boot ok\npassword=***\n");
}

#[test]
fn test_redact_log_text_keeps_a_line_without_a_secret_key() {
    // Arrange
    let text = "user=admin\n";

    // Act
    let result = redact_log_text(text);

    // Assert
    assert_eq!(result, "user=admin\n");
}

#[test]
fn test_redact_log_text_redacts_a_second_secret_on_the_line() {
    // Arrange — only the first `key=value` used to be inspected.
    let text = "user=admin password=s3cret\n";

    // Act
    let result = redact_log_text(text);

    // Assert
    assert_eq!(result, "user=admin password=***\n");
}

#[test]
fn test_redact_log_text_redacts_with_spaces_around_the_equals() {
    // Arrange — `password = x` must match the key just like `password=x`.
    let text = "password = s3cret\n";

    // Act
    let result = redact_log_text(text);

    // Assert
    assert_eq!(result, "password = ***\n");
}

#[test]
fn test_redact_log_text_keeps_a_line_with_two_non_secret_keys() {
    // Arrange
    let text = "user=admin host=192.0.2.1\n";

    // Act
    let result = redact_log_text(text);

    // Assert
    assert_eq!(result, "user=admin host=192.0.2.1\n");
}

#[test]
fn test_write_private_file_narrows_an_existing_file_to_0600()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a pre-existing file keeps its inode, so the open mode is not enough.
    use std::os::unix::fs::PermissionsExt;

    let path =
        std::env::temp_dir().join(format!("sagemcom-cli-private-{}.log", std::process::id()));
    std::fs::write(&path, "old")?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;

    // Act
    write_private_file(&path, "new")?;

    // Assert
    assert_eq!(
        std::fs::metadata(&path)?.permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(std::fs::read_to_string(&path)?, "new");
    let _ = std::fs::remove_file(&path);
    Ok(())
}

#[test]
fn test_redact_log_text_keeps_the_write_only_sentinel() {
    // Arrange — the redaction pass exempts the sentinel (`DESIGN.md` §12.2).
    let text = "password=_XMO_WRITE_ONLY_";

    // Act
    let result = redact_log_text(text);

    // Assert
    assert_eq!(result, "password=_XMO_WRITE_ONLY_");
}

#[test]
fn test_redact_log_text_preserves_a_missing_trailing_newline() {
    // Arrange
    let text = "password=x";

    // Act
    let result = redact_log_text(text);

    // Assert
    assert_eq!(result, "password=***");
}

#[test]
fn test_python_str_renders_none_and_booleans() {
    // Act and Assert
    assert_eq!(python_str(None), "None");
    assert_eq!(python_str(Some(&Value::Null)), "None");
    assert_eq!(python_str(Some(&json!(true))), "True");
    assert_eq!(python_str(Some(&json!(false))), "False");
}

#[test]
fn test_python_str_renders_numbers_and_strings() {
    // Act and Assert
    assert_eq!(python_str(Some(&json!(443))), "443");
    assert_eq!(python_str(Some(&json!(1.5))), "1.5");
    assert_eq!(python_str(Some(&json!("x"))), "x");
}

// ------------------------------------------------------- raw reads (RT76)

/// Build one successful `getValue` outcome without a capability.
fn ok_outcome(xpath: &str, value: Value) -> ActionOutcome {
    ActionOutcome {
        method: "getValue".to_owned(),
        xpath: Some(xpath.to_owned()),
        ok: true,
        value: Some(value),
        parameters: None,
        capability: None,
        error: None,
    }
}

/// Build one successful `getValue` outcome with a capability.
fn ok_outcome_with_capability(xpath: &str, value: Value, capability: Value) -> ActionOutcome {
    ActionOutcome {
        capability: Some(capability),
        ..ok_outcome(xpath, value)
    }
}

/// Build one failed `getValue` outcome.
fn failed_outcome(xpath: &str, description: Option<&str>) -> ActionOutcome {
    ActionOutcome {
        method: "getValue".to_owned(),
        xpath: Some(xpath.to_owned()),
        ok: false,
        value: None,
        parameters: None,
        capability: None,
        error: Some(WireError {
            code: Some(16_777_221),
            description: description.map(str::to_owned),
        }),
    }
}

#[test]
fn test_summarize_dict_below_depth_is_the_key_count() {
    // Arrange
    let value = json!({"a": 1, "b": 2});

    // Act
    let summary = summarize(&value, 0);

    // Assert
    assert_eq!(summary, json!("{2 keys}"));
}

#[test]
fn test_summarize_dict_expands_one_level() {
    // Arrange
    let value = json!({"a": {"b": 1}});

    // Act
    let summary = summarize(&value, 1);

    // Assert
    assert_eq!(summary, json!({"a": "{1 keys}"}));
}

#[test]
fn test_summarize_list_below_depth_is_the_item_count() {
    // Arrange
    let value = json!([1, 2, 3]);

    // Act
    let summary = summarize(&value, 0);

    // Assert
    assert_eq!(summary, json!("[3 items]"));
}

#[test]
fn test_summarize_empty_list_is_the_item_count_at_any_depth() {
    // Arrange
    let value = json!([]);

    // Act
    let summary = summarize(&value, 5);

    // Assert
    assert_eq!(summary, json!("[0 items]"));
}

#[test]
fn test_summarize_list_with_alias_keeps_len_ids_and_item() {
    // Arrange
    let value = json!([{"Alias": "a", "Status": "UP"}, {"Alias": "b"}]);

    // Act
    let summary = summarize(&value, 1);

    // Assert
    assert_eq!(
        summary,
        json!({"_len": 2, "_ids": ["a", "b"], "_item": "{2 keys}"})
    );
}

#[test]
fn test_summarize_list_prefers_alias_over_name_and_uid() {
    // Arrange
    let value = json!([{"uid": 7, "Name": "n", "Alias": "a"}]);

    // Act
    let summary = summarize(&value, 1);

    // Assert
    assert_eq!(summary.get("_ids"), Some(&json!(["a"])));
}

#[test]
fn test_summarize_list_uses_name_without_alias() {
    // Arrange
    let value = json!([{"uid": 7, "Name": "n"}]);

    // Act
    let summary = summarize(&value, 1);

    // Assert
    assert_eq!(summary.get("_ids"), Some(&json!(["n"])));
}

#[test]
fn test_summarize_list_uses_uid_without_alias_or_name() {
    // Arrange
    let value = json!([{"uid": 7}]);

    // Act
    let summary = summarize(&value, 1);

    // Assert
    assert_eq!(summary.get("_ids"), Some(&json!([7])));
}

#[test]
fn test_summarize_list_without_id_keys_omits_ids() {
    // Arrange
    let value = json!([{"IPAddress": "192.0.2.10"}]);

    // Act
    let summary = summarize(&value, 1);

    // Assert
    assert_eq!(summary, json!({"_len": 1, "_item": "{1 keys}"}));
}

#[test]
fn test_summarize_list_of_scalars_keeps_the_scalar_item() {
    // Arrange
    let value = json!([1, 2]);

    // Act
    let summary = summarize(&value, 1);

    // Assert
    assert_eq!(summary, json!({"_len": 2, "_item": 1}));
}

#[test]
fn test_summarize_list_keeps_only_the_first_fifty_ids() {
    // Arrange
    let items: Vec<Value> = (0..51).map(|uid| json!({"uid": uid})).collect();
    let value = Value::Array(items);

    // Act
    let summary = summarize(&value, 1);

    // Assert
    assert_eq!(
        summary.get("_ids").and_then(Value::as_array).map(Vec::len),
        Some(50)
    );
}

#[test]
fn test_summarize_later_item_without_the_id_key_is_null() {
    // Arrange
    let value = json!([{"uid": 1}, {"Alias": "b"}]);

    // Act
    let summary = summarize(&value, 1);

    // Assert
    assert_eq!(summary.get("_ids"), Some(&json!([1, Value::Null])));
}

#[test]
fn test_summarize_scalar_is_unchanged() {
    // Arrange
    let value = json!("UP");

    // Act
    let summary = summarize(&value, 3);

    // Assert
    assert_eq!(summary, json!("UP"));
}

#[test]
fn test_describe_row_projects_the_oracle_fields() {
    // Arrange
    let capability = json!({
        "name": "Config",
        "type": "interface:Firewall:Config xmo:int32 xmo:number xmo:value",
        "flags": {"config": true},
        "default-value": "LOW",
        "restrictions": {
            "enum-values": [{"name": "LOW", "value": "low"}, {"name": "HIGH", "value": "high"}],
            "min-value": 0,
            "max-value": 4,
            "min-length": 1,
            "max-length": 8,
            "pattern": "^[A-Z]+$"
        }
    });
    let outcome = ok_outcome_with_capability("Device/Firewall/Config", json!("LOW"), capability);

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(
        row,
        json!({
            "xpath": "Device/Firewall/Config",
            "value": "LOW",
            "type": "int32",
            "writable": true,
            "kind": "config",
            "enum": ["LOW", "HIGH"],
            "min-value": 0,
            "max-value": 4,
            "min-length": 1,
            "max-length": 8,
            "pattern": "^[A-Z]+$",
            "default": "LOW"
        })
    );
}

#[test]
fn test_describe_row_container_value_is_a_node() {
    // Arrange
    let outcome = ok_outcome_with_capability(
        "Device/Firewall",
        json!({"Enable": true, "Config": "LOW"}),
        json!({"type": "xmo:boolean"}),
    );

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(row.get("value"), Some(&json!("<node>")));
}

#[test]
fn test_describe_row_single_key_object_is_unwrapped() {
    // Arrange — `_parse_action` strips the wrapper before `describe` sees it.
    let outcome = ok_outcome("Device/Firewall/Enable", json!({"Enable": true}));

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(row.get("value"), Some(&json!(true)));
}

#[test]
fn test_describe_row_type_takes_the_first_xmo_entry() {
    // Arrange
    let outcome = ok_outcome_with_capability(
        "Device/X",
        json!("UP"),
        json!({"type": "interface:X xmo:boolean xmo:value"}),
    );

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(row.get("type"), Some(&json!("boolean")));
}

#[test]
fn test_describe_row_without_capability_has_nulls() {
    // Arrange
    let outcome = ok_outcome("Device/X", json!("UP"));

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(row.get("type"), Some(&Value::Null));
    assert_eq!(row.get("writable"), Some(&json!(false)));
    assert_eq!(row.get("kind"), Some(&Value::Null));
}

#[test]
fn test_describe_row_read_only_flag_beats_config() {
    // Arrange
    let outcome = ok_outcome_with_capability(
        "Device/X",
        json!("UP"),
        json!({"flags": {"config": true, "read-only": true}}),
    );

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(row.get("writable"), Some(&json!(false)));
}

#[test]
fn test_describe_row_kind_prefers_statistic() {
    // Arrange
    let outcome = ok_outcome_with_capability(
        "Device/X",
        json!(1),
        json!({"flags": {"statistic": true, "key": true, "config": true}}),
    );

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(row.get("kind"), Some(&json!("statistic")));
}

#[test]
fn test_describe_row_kind_falls_back_to_key() {
    // Arrange
    let outcome = ok_outcome_with_capability("Device/X", json!(1), json!({"flags": {"key": true}}));

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(row.get("kind"), Some(&json!("key")));
}

#[test]
fn test_describe_row_without_restrictions_omits_the_optional_keys() {
    // Arrange
    let outcome =
        ok_outcome_with_capability("Device/X", json!("UP"), json!({"type": "xmo:string"}));

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(row.get("enum"), None);
    assert_eq!(row.get("min-value"), None);
    assert_eq!(row.get("default"), None);
}

#[test]
fn test_describe_row_empty_enum_is_omitted() {
    // Arrange
    let outcome = ok_outcome_with_capability(
        "Device/X",
        json!("UP"),
        json!({"restrictions": {"enum-values": []}}),
    );

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(row.get("enum"), None);
}

#[test]
fn test_describe_row_failure_is_the_xpath_and_the_description() {
    // Arrange
    let outcome = failed_outcome("Device/X", Some("XMO_UNKNOWN_PATH_ERR"));

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(
        row,
        json!({"xpath": "Device/X", "error": "XMO_UNKNOWN_PATH_ERR"})
    );
}

#[test]
fn test_describe_row_failure_without_a_description_is_null() {
    // Arrange
    let outcome = failed_outcome("Device/X", None);

    // Act
    let row = describe_row(outcome);

    // Assert
    assert_eq!(row, json!({"xpath": "Device/X", "error": Value::Null}));
}

#[test]
fn test_multi_value_maps_each_xpath_to_its_value() {
    // Arrange
    let xpaths = ["Device/A".to_owned(), "Device/B".to_owned()];
    let outcomes = [
        ok_outcome("Device/A", json!(100)),
        ok_outcome("Device/B", json!("SER-1")),
    ];

    // Act
    let value = multi_value(&xpaths, outcomes);

    // Assert
    assert_eq!(value, json!({"Device/A": 100, "Device/B": "SER-1"}));
}

#[test]
fn test_multi_value_failure_becomes_an_error_object() {
    // Arrange
    let xpaths = ["Device/A".to_owned(), "Device/B".to_owned()];
    let outcomes = [
        ok_outcome("Device/A", json!(100)),
        failed_outcome("Device/B", Some("XMO_UNKNOWN_PATH_ERR")),
    ];

    // Act
    let value = multi_value(&xpaths, outcomes);

    // Assert
    assert_eq!(
        value,
        json!({"Device/A": 100, "Device/B": {"error": "XMO_UNKNOWN_PATH_ERR"}})
    );
}

#[test]
fn test_multi_value_unwraps_a_single_key_object() {
    // Arrange
    let xpaths = ["Device/DeviceInfo".to_owned()];
    let outcomes = [ok_outcome(
        "Device/DeviceInfo",
        json!({"DeviceInfo": {"UpTime": 1}}),
    )];

    // Act
    let value = multi_value(&xpaths, outcomes);

    // Assert
    assert_eq!(value, json!({"Device/DeviceInfo": {"UpTime": 1}}));
}

#[test]
fn test_multi_value_absent_value_is_null() {
    // Arrange
    let xpaths = ["Device/A".to_owned()];
    let mut outcome = ok_outcome("Device/A", Value::Null);
    outcome.value = None;

    // Act
    let value = multi_value(&xpaths, [outcome]);

    // Assert
    assert_eq!(value, json!({"Device/A": Value::Null}));
}

#[test]
fn test_multi_value_failure_without_description_is_null() {
    // Arrange
    let xpaths = ["Device/A".to_owned()];
    let outcomes = [failed_outcome("Device/A", None)];

    // Act
    let value = multi_value(&xpaths, outcomes);

    // Assert
    assert_eq!(value, json!({"Device/A": {"error": Value::Null}}));
}

// -------------------------------------------- registration and parity (RT78)

/// Set the ten oracle group subcommands (`cli.py:617-1710`) plus `daemon`.
const GROUP_NAMES: [&str; 11] = [
    "host", "wifi", "dhcp", "portfw", "dmz", "upnp", "firewall", "ddns", "diag", "system", "daemon",
];

/// Set the six daemon leaves that the tree registers.
const DAEMON_LEAVES: [&str; 6] = [
    "daemon status",
    "daemon config show",
    "daemon check-now",
    "daemon reboot",
    "daemon stop",
    "daemon reload",
];

/// Set the seven configuration leaves that the tree registers.
const CONFIG_LEAVES: [&str; 7] = [
    "config init",
    "config path",
    "config list",
    "config get",
    "config set",
    "config migrate",
    "config doctor",
];

/// Set the 36 read leaves of this epic (16 top-level plus 20 group leaves).
const READ_LEAVES: [&str; 36] = [
    "get",
    "tree",
    "describe",
    "commands",
    "paths",
    "status",
    "info",
    "hosts",
    "wan",
    "fiber",
    "lan",
    "dns",
    "time",
    "voice",
    "usb",
    "leds",
    "host show",
    "wifi list",
    "wifi show",
    "wifi radios",
    "wifi clients",
    "wifi neighbors",
    "wifi steering show",
    "wifi mac-filter show",
    "wifi radio-advanced",
    "dhcp leases",
    "dhcp reservations",
    "portfw list",
    "dmz show",
    "firewall show",
    "ddns show",
    "upnp show",
    "diag arp",
    "diag speedtest-results",
    "system logs",
    "system accounts",
];

/// Set the 44 write leaves that RE8 and Phase 4 own.
///
/// RE8.P1 registers the five raw tools; the group and system writes follow in
/// later tasks, and Phase 4 adds the additional modem controls.
const WRITE_LEAVES: [&str; 44] = [
    "set",
    "add",
    "delete",
    "rpc",
    "batch",
    "host rename",
    "host set-type",
    "host forget",
    "host block",
    "host unblock",
    "host hide",
    "host unhide",
    "wifi set",
    "wifi radio-set",
    "wifi wps",
    "wifi scan",
    "wifi steering set",
    "wifi mac-filter set",
    "dhcp reserve",
    "dhcp unreserve",
    "dhcp set",
    "portfw add",
    "portfw rm",
    "portfw enable",
    "portfw disable",
    "dmz set",
    "dmz off",
    "firewall level",
    "firewall ping",
    "firewall set",
    "time set",
    "dns set",
    "ddns set",
    "upnp on",
    "upnp off",
    "diag ping",
    "diag traceroute",
    "diag nslookup",
    "diag arping",
    "diag dhcp-servers",
    "diag speedtest",
    "system reboot",
    "system factory-reset",
    "system password",
];

/// Map every read leaf to the functional test that proves it.
const READ_LEAF_TESTS: [(&str, &str); 36] = [
    ("get", "test_cli_get_single_xpath"),
    ("tree", "test_cli_tree_default_depth"),
    ("describe", "test_cli_describe_single"),
    ("commands", "test_cli_commands_lists_every_group"),
    ("paths", "test_cli_paths_catalog_unavailable_exit_four"),
    ("status", "test_cli_status"),
    ("info", "test_cli_info"),
    ("hosts", "test_cli_hosts"),
    ("wan", "test_cli_wan"),
    ("fiber", "test_cli_fiber"),
    ("lan", "test_cli_lan"),
    ("dns", "test_cli_dns"),
    ("time", "test_cli_time"),
    ("voice", "test_cli_voice"),
    ("usb", "test_cli_usb"),
    ("leds", "test_cli_leds_read_sends_no_write"),
    ("host show", "test_cli_host_show"),
    ("wifi list", "test_cli_wifi_list"),
    ("wifi show", "test_cli_wifi_show"),
    ("wifi radios", "test_cli_wifi_radios"),
    ("wifi clients", "test_cli_wifi_clients"),
    ("wifi neighbors", "test_cli_wifi_neighbors"),
    ("wifi steering show", "test_cli_wifi_steering_show"),
    ("wifi mac-filter show", "test_cli_wifi_mac_filter_show"),
    ("wifi radio-advanced", "test_cli_wifi_radio_advanced"),
    ("dhcp leases", "test_cli_dhcp_leases"),
    ("dhcp reservations", "test_cli_dhcp_reservations"),
    ("portfw list", "test_cli_portfw_list"),
    ("dmz show", "test_cli_dmz_show"),
    ("firewall show", "test_cli_firewall_show"),
    ("ddns show", "test_cli_ddns_show"),
    ("upnp show", "test_cli_upnp_show"),
    ("diag arp", "test_cli_diag_arp"),
    ("diag speedtest-results", "test_cli_diag_speedtest_results"),
    ("system logs", "test_cli_system_logs"),
    ("system accounts", "test_cli_system_accounts"),
];

/// Map every registered write leaf to the functional test that proves it
/// (`PARITY.md` §4.2, §4.3, and the Phase 4 extensions).
const WRITE_LEAF_TESTS: [(&str, &str); 44] = [
    ("set", "test_cli_set_str_emits_a_string_set_value"),
    ("add", "test_cli_add_emits_an_add_child_action"),
    (
        "delete",
        "test_cli_delete_with_yes_sends_exactly_one_action",
    ),
    ("rpc", "test_cli_rpc_key_value_parameters"),
    ("batch", "test_cli_batch_reports_per_action_outcomes"),
    ("host rename", "test_cli_host_rename_sets_the_friendly_name"),
    (
        "host set-type",
        "test_cli_host_set_type_sets_the_device_type",
    ),
    ("host forget", "test_cli_host_forget_deletes_the_host"),
    (
        "host block",
        "test_cli_host_block_writes_unblock_hours_count",
    ),
    ("host unblock", "test_cli_host_unblock_writes_zero"),
    ("host hide", "test_cli_host_hide_writes_true"),
    ("host unhide", "test_cli_host_unhide_writes_false"),
    (
        "wifi set",
        "test_cli_wifi_set_sends_only_the_supplied_parameters",
    ),
    (
        "wifi radio-set",
        "test_cli_wifi_radio_set_auto_channel_sets_the_auto_flag",
    ),
    (
        "wifi wps",
        "test_cli_wifi_wps_starts_wps_on_the_access_point",
    ),
    ("wifi scan", "test_cli_wifi_scan_returns_the_scan_action"),
    (
        "wifi steering set",
        "test_cli_wifi_steering_set_sends_the_changes",
    ),
    (
        "wifi mac-filter set",
        "test_cli_wifi_mac_filter_set_updates_mode_and_addresses",
    ),
    (
        "dhcp reserve",
        "test_cli_dhcp_reserve_adds_a_static_address",
    ),
    (
        "dhcp unreserve",
        "test_cli_dhcp_unreserve_deletes_the_reservation",
    ),
    ("dhcp set", "test_cli_dhcp_set_sends_the_pool_changes"),
    ("portfw add", "test_cli_portfw_add_creates_the_rule"),
    ("portfw rm", "test_cli_portfw_rm_deletes_the_rules"),
    (
        "portfw enable",
        "test_cli_portfw_enable_sets_the_enable_flag",
    ),
    (
        "portfw disable",
        "test_cli_portfw_disable_clears_the_enable_flag",
    ),
    ("dmz set", "test_cli_dmz_set_enables_the_dmz"),
    ("dmz off", "test_cli_dmz_off_disables_the_dmz"),
    (
        "firewall level",
        "test_cli_firewall_level_canonicalises_advanced",
    ),
    (
        "firewall ping",
        "test_cli_firewall_ping_sets_the_interface_flag",
    ),
    ("firewall set", "test_cli_firewall_set_sends_both_flags"),
    ("time set", "test_cli_time_set_sends_the_changes"),
    ("dns set", "test_cli_dns_set_sends_the_changes"),
    ("ddns set", "test_cli_ddns_set_sends_the_client_changes"),
    ("upnp on", "test_cli_upnp_on_enables_upnp"),
    ("upnp off", "test_cli_upnp_off_disables_upnp"),
    ("diag ping", "test_cli_diag_ping_sends_the_ping_rpc"),
    (
        "diag traceroute",
        "test_cli_diag_traceroute_sends_the_trace_route_rpc",
    ),
    (
        "diag nslookup",
        "test_cli_diag_nslookup_sends_the_nslookup_rpc",
    ),
    ("diag arping", "test_cli_diag_arping_sends_the_arping_rpc"),
    (
        "diag dhcp-servers",
        "test_cli_diag_dhcp_servers_sends_the_dhcp_server_list_rpc",
    ),
    (
        "diag speedtest",
        "test_cli_diag_speedtest_sends_the_speed_test_rpc",
    ),
    (
        "system reboot",
        "test_cli_system_reboot_with_yes_sends_one_reboot_action",
    ),
    (
        "system factory-reset",
        "test_cli_system_factory_reset_with_yes_sends_one_reinitialize",
    ),
    (
        "system password",
        "test_cli_system_password_with_yes_sends_one_change_clear_password",
    ),
];

/// Set the functional test source, checked for every named test.
const FUNCTIONAL_SOURCE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/functional/main.rs"
));

/// Return one row for every leaf of the clap command tree.
fn all_leaf_rows() -> Vec<Value> {
    use clap::CommandFactory;

    command_rows_in(&crate::cli::Cli::command(), "")
}

/// Return the `cmd` of every leaf row, sorted.
fn leaf_paths() -> Vec<String> {
    let mut paths: Vec<String> = all_leaf_rows()
        .iter()
        .filter_map(|row| row.get("cmd").and_then(Value::as_str).map(str::to_owned))
        .collect();
    paths.sort();
    paths
}

/// Return one leaf row by its command path.
fn leaf_row(path: &str) -> Value {
    all_leaf_rows()
        .into_iter()
        .find(|row| row.get("cmd").and_then(Value::as_str) == Some(path))
        .unwrap_or(Value::Null)
}

/// Return the group names that the clap root registers.
fn root_group_names() -> Vec<String> {
    use clap::CommandFactory;

    crate::cli::Cli::command()
        .get_subcommands()
        .map(|subcommand| subcommand.get_name().to_owned())
        .filter(|name| GROUP_NAMES.contains(&name.as_str()))
        .collect()
}

#[test]
fn test_clap_tree_registers_ten_oracle_groups_and_daemon() {
    // Arrange
    let mut expected = GROUP_NAMES.map(str::to_owned).to_vec();
    expected.sort();

    // Act
    let mut groups = root_group_names();
    groups.sort();

    // Assert
    assert_eq!(groups, expected);
}

#[test]
fn test_clap_tree_registers_the_daemon_leaves() {
    // Arrange
    let mut expected = DAEMON_LEAVES.map(str::to_owned).to_vec();
    expected.sort();

    // Act
    let mut registered: Vec<String> = leaf_paths()
        .into_iter()
        .filter(|path| DAEMON_LEAVES.contains(&path.as_str()))
        .collect();
    registered.sort();

    // Assert
    assert_eq!(registered, expected);
}

#[test]
fn test_commands_leaf_rows_lists_every_read_leaf() {
    // Arrange
    let mut expected = READ_LEAVES.map(str::to_owned).to_vec();
    expected.sort();

    // Act
    let mut registered: Vec<String> = READ_LEAVES
        .iter()
        .map(|leaf| (*leaf).to_owned())
        .filter(|leaf| leaf_paths().contains(leaf))
        .collect();
    registered.sort();

    // Assert
    assert_eq!(registered, expected);
}

/// Return the registered write leaves of the clap tree, sorted.
fn registered_write_leaves() -> Vec<String> {
    let mut registered: Vec<String> = leaf_paths()
        .into_iter()
        .filter(|path| WRITE_LEAVES.contains(&path.as_str()))
        .collect();
    registered.sort();
    registered
}

#[test]
fn test_commands_leaf_rows_lists_every_registered_write_leaf() {
    // Arrange
    let mut expected: Vec<String> = WRITE_LEAVES.iter().map(|leaf| (*leaf).to_owned()).collect();
    expected.sort();

    // Act — the clap tree is the source of truth, not the table itself.
    let registered = registered_write_leaves();

    // Assert
    assert_eq!(registered, expected);
}

#[test]
fn test_commands_leaf_rows_have_no_unexpected_leaf() {
    // Arrange
    let allowed: Vec<String> = READ_LEAVES
        .iter()
        .copied()
        .chain(WRITE_LEAVES)
        .chain(DAEMON_LEAVES)
        .chain(CONFIG_LEAVES)
        .chain(["login", "logout"])
        .map(str::to_owned)
        .collect();

    // Act
    let unexpected: Vec<String> = leaf_paths()
        .into_iter()
        .filter(|path| !allowed.contains(path))
        .collect();

    // Assert
    assert_eq!(unexpected, Vec::<String>::new());
}

#[test]
fn test_write_leaf_table_covers_every_registered_write_leaf() {
    // Arrange — the unit table must equal the leaves the clap tree registers.
    let expected = registered_write_leaves();

    // Act
    let mut mapped: Vec<String> = WRITE_LEAF_TESTS
        .iter()
        .map(|(leaf, _)| (*leaf).to_owned())
        .collect();
    mapped.sort();

    // Assert
    assert_eq!(mapped, expected);
}

#[test]
fn test_write_leaf_table_names_an_existing_functional_test() {
    // Arrange
    let missing: Vec<&str> = WRITE_LEAF_TESTS
        .iter()
        .map(|(_, test)| *test)
        .filter(|test| !FUNCTIONAL_SOURCE.contains(&format!("fn {test}(")))
        .collect();

    // Act and Assert
    assert_eq!(missing, Vec::<&str>::new());
}

#[test]
fn test_commands_leaf_row_lists_the_arguments_and_options() {
    // Arrange
    let get = leaf_row("get");
    let tree = leaf_row("tree");
    let describe = leaf_row("describe");
    let host_show = leaf_row("host show");

    // Act and Assert
    assert_eq!(get.get("args"), Some(&json!(["XPATHS..."])));
    assert_eq!(get.get("opts"), Some(&json!([])));
    assert_eq!(tree.get("args"), Some(&json!(["XPATH?"])));
    assert_eq!(tree.get("opts"), Some(&json!(["-d/--depth=N"])));
    assert_eq!(describe.get("args"), Some(&json!(["XPATHS..."])));
    assert_eq!(host_show.get("args"), Some(&json!(["IDENT"])));
}

#[test]
fn test_commands_leaf_row_lists_flags_and_value_options() {
    // Arrange
    let wifi_clients = leaf_row("wifi clients");
    let system_logs = leaf_row("system logs");

    // Act
    let client_opts = wifi_clients
        .get("opts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let log_opts = system_logs
        .get("opts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    // Assert
    assert!(client_opts.contains(&json!("-a/--all")));
    assert!(log_opts.contains(&json!("--save=PATH")));
    assert!(log_opts.contains(&json!("--tail=N")));
}

#[test]
fn test_commands_leaf_row_has_the_first_help_line() {
    // Arrange
    let get = leaf_row("get");

    // Act
    let help = get.get("help").and_then(Value::as_str).unwrap_or_default();

    // Assert
    assert_eq!(help, "Return the values at one or more XPath expressions.");
}

#[test]
fn test_read_leaf_table_covers_every_read_leaf() {
    // Arrange
    let mut expected = READ_LEAVES.map(str::to_owned).to_vec();
    expected.sort();

    // Act
    let mut mapped: Vec<String> = READ_LEAF_TESTS
        .iter()
        .map(|(leaf, _)| (*leaf).to_owned())
        .collect();
    mapped.sort();

    // Assert
    assert_eq!(mapped, expected);
}

#[test]
fn test_read_leaf_table_names_an_existing_functional_test() {
    // Arrange
    let missing: Vec<&str> = READ_LEAF_TESTS
        .iter()
        .map(|(_, test)| *test)
        .filter(|test| !FUNCTIONAL_SOURCE.contains(&format!("fn {test}(")))
        .collect();

    // Act and Assert
    assert_eq!(missing, Vec::<&str>::new());
}

#[test]
fn test_paths_returns_the_typed_catalog_unavailable_error() {
    // Arrange — the catalog asset is a named exclusion (`PARITY.md` §7.2).
    let global = crate::cli::GlobalArgs::default();
    let mut config = sagemcom_config::Config::default();
    config.modem.host = String::new();
    config.modem.user = String::new();
    config.control.socket_path = String::new();
    let resolved = crate::config::ResolvedConfig {
        config,
        path: PathBuf::from("/tmp/config.toml"),
    };
    let options = crate::output::OutputOptions {
        format: crate::cli::Format::Json,
        fields: Vec::new(),
        where_: Vec::new(),
        limit: None,
        show_secrets: false,
        human: crate::output::human::HumanRender::default(),
    };
    let context = crate::cli::RunContext {
        global: &global,
        resolved: &resolved,
        options: &options,
    };

    // Act
    let Err(error) = run_paths(&context, &["__no_such_term__".to_owned()]) else {
        panic!("paths never returns a row");
    };

    // Assert
    assert_eq!(error.exit_code(), 4);
    assert_eq!(
        error,
        CliError::Api(ApiError::UnknownPath("catalog unavailable".to_owned()))
    );
}

#[test]
fn test_action_error_with_a_description_is_a_router_error() {
    // Arrange
    let outcome = failed_outcome("Device/NoSuchLeaf", Some("XMO_UNKNOWN_PATH_ERR"));

    // Act
    let error = action_error(&outcome);

    // Assert
    assert_eq!(
        error,
        ApiError::Router(RouterError {
            description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
            code: Some(16_777_221),
            xpath: Some("Device/NoSuchLeaf".to_owned()),
        })
    );
}

#[test]
fn test_action_error_without_a_description_uses_the_fallback() {
    // Arrange
    let outcome = failed_outcome("Device/X", None);

    // Act
    let error = action_error(&outcome);

    // Assert
    assert_eq!(
        error,
        ApiError::Router(RouterError {
            description: "action failed without a description".to_owned(),
            code: Some(16_777_221),
            xpath: Some("Device/X".to_owned()),
        })
    );
}

#[test]
fn test_command_row_omits_an_inherited_option() {
    // Arrange — the root-global flags are not leaf options.
    let command = clap::Command::new("x")
        .arg(clap::Arg::new("host").long("host"))
        .arg(
            clap::Arg::new("raw")
                .long("raw")
                .action(clap::ArgAction::SetTrue),
        );

    // Act
    let row = command_row(&command, "x");

    // Assert
    assert_eq!(row.get("opts"), Some(&json!(["--raw"])));
}

// ---------------------------------------------------------------- write helpers

/// Build one successful non-`getValue` outcome.
fn write_outcome(method: &str, xpath: &str, parameters: Value) -> ActionOutcome {
    ActionOutcome {
        method: method.to_owned(),
        xpath: Some(xpath.to_owned()),
        ok: true,
        value: None,
        parameters: Some(parameters),
        capability: None,
        error: None,
    }
}

/// Build one failed non-`getValue` outcome.
fn failed_write_outcome(method: &str, xpath: &str) -> ActionOutcome {
    ActionOutcome {
        method: method.to_owned(),
        xpath: Some(xpath.to_owned()),
        ok: false,
        value: None,
        parameters: None,
        capability: None,
        error: Some(WireError {
            code: Some(16_777_221),
            description: Some("XMO_UNKNOWN_PATH_ERR".to_owned()),
        }),
    }
}

#[test]
fn test_parse_value_str_keeps_the_text_even_when_it_looks_numeric() {
    // Arrange
    let raw = "5";

    // Act
    let value = parse_value(raw, ValueKind::Str);

    // Assert
    assert_eq!(value, Ok(json!("5")));
}

#[test]
fn test_parse_value_int_parses_a_number() {
    // Arrange
    let raw = "5";

    // Act
    let value = parse_value(raw, ValueKind::Int);

    // Assert
    assert_eq!(value, Ok(json!(5)));
}

#[test]
fn test_parse_value_int_accepts_the_i64_bounds() {
    // Arrange — the oracle's Python int is unbounded; the JSON number is i64.
    let raw = ["-9223372036854775808", "9223372036854775807"];

    // Act
    let values: Vec<Result<Value, CliError>> = raw
        .iter()
        .map(|raw| parse_value(raw, ValueKind::Int))
        .collect();

    // Assert
    assert_eq!(
        values,
        [
            Ok(json!(-9_223_372_036_854_775_808_i64)),
            Ok(json!(9_223_372_036_854_775_807_u64)),
        ]
    );
}

#[test]
fn test_parse_value_int_rejects_text() {
    // Arrange
    let raw = "x";

    // Act
    let value = parse_value(raw, ValueKind::Int);

    // Assert
    assert_eq!(value, Err(CliError::Usage("not an integer: x".to_owned())));
}

#[test]
fn test_parse_value_int_rejects_an_overflow() {
    // Arrange
    let raw = "9223372036854775808";

    // Act
    let value = parse_value(raw, ValueKind::Int);

    // Assert
    assert_eq!(
        value,
        Err(CliError::Usage(
            "not an integer: 9223372036854775808".to_owned()
        ))
    );
}

#[test]
fn test_parse_value_bool_accepts_the_true_words_case_insensitively() {
    // Arrange
    let raw = ["1", "true", "yes", "on", "TRUE"];

    // Act
    let values: Vec<Result<Value, CliError>> = raw
        .iter()
        .map(|raw| parse_value(raw, ValueKind::Bool))
        .collect();

    // Assert
    assert_eq!(
        values,
        [
            Ok(json!(true)),
            Ok(json!(true)),
            Ok(json!(true)),
            Ok(json!(true)),
            Ok(json!(true)),
        ]
    );
}

#[test]
fn test_parse_value_bool_accepts_the_false_words() {
    // Arrange
    let raw = ["0", "false", "no", "off", "Off"];

    // Act
    let values: Vec<Result<Value, CliError>> = raw
        .iter()
        .map(|raw| parse_value(raw, ValueKind::Bool))
        .collect();

    // Assert
    assert_eq!(
        values,
        [
            Ok(json!(false)),
            Ok(json!(false)),
            Ok(json!(false)),
            Ok(json!(false)),
            Ok(json!(false)),
        ]
    );
}

#[test]
fn test_parse_value_bool_rejects_other_text() {
    // Arrange
    let raw = "maybe";

    // Act
    let value = parse_value(raw, ValueKind::Bool);

    // Assert
    assert_eq!(
        value,
        Err(CliError::Usage("not a boolean: maybe".to_owned()))
    );
}

#[test]
fn test_parse_value_json_parses_an_object() {
    // Arrange
    let raw = r#"{"a":1}"#;

    // Act
    let value = parse_value(raw, ValueKind::Json);

    // Assert
    assert_eq!(value, Ok(json!({"a": 1})));
}

#[test]
fn test_parse_value_json_rejects_malformed_text() {
    // Arrange
    let raw = "{bad";

    // Act
    let value = parse_value(raw, ValueKind::Json);

    // Assert
    assert!(matches!(value, Err(CliError::Usage(_))));
}

#[test]
fn test_parse_value_auto_parses_a_json_literal() {
    // Arrange — auto tries JSON first, so `true` is a boolean.
    let raw = "true";

    // Act
    let value = parse_value(raw, ValueKind::Auto);

    // Assert
    assert_eq!(value, Ok(json!(true)));
}

#[test]
fn test_parse_value_auto_parses_a_json_number() {
    // Arrange
    let raw = "5";

    // Act
    let value = parse_value(raw, ValueKind::Auto);

    // Assert
    assert_eq!(value, Ok(json!(5)));
}

#[test]
fn test_parse_value_auto_keeps_plain_text() {
    // Arrange
    let raw = "hello";

    // Act
    let value = parse_value(raw, ValueKind::Auto);

    // Assert
    assert_eq!(value, Ok(json!("hello")));
}

#[test]
fn test_parse_value_auto_empty_text_is_an_empty_string() {
    // Arrange
    let raw = "";

    // Act
    let value = parse_value(raw, ValueKind::Auto);

    // Assert
    assert_eq!(value, Ok(json!("")));
}

#[test]
fn test_default_guarded_methods_are_delete_child_reboot_and_reinitialize() {
    // Arrange — one set per gate, so a leaf can narrow it (`DESIGN.md` §12.4).

    // Act and Assert
    assert_eq!(GUARDED_METHODS, ["deleteChild", "reboot", "reinitialize"]);
}

#[test]
fn test_rpc_guarded_methods_are_reboot_and_reinitialize() {
    // Arrange — the oracle's `rpc` gate never confirms `deleteChild`
    // (`cli.py:433`).

    // Act and Assert
    assert_eq!(RPC_GUARDED_METHODS, ["reboot", "reinitialize"]);
}

#[test]
fn test_write_gate_dry_run_previews_before_the_yes_check() {
    // Arrange — a destructive action without `--yes` still previews.
    let actions = vec![Action::delete_child("Device/NAT/PortMappings/PortMapping")];
    let gate = WriteGate {
        dry_run: true,
        yes: false,
        what: "delete".to_owned(),
        requires_confirmation: false,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Delete,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(
        result,
        Ok(Some(json!({
            "dry_run": true,
            "actions": [{
                "method": "deleteChild",
                "xpath": "Device/NAT/PortMappings/PortMapping",
            }],
        })))
    );
}

#[test]
fn test_write_gate_destructive_action_without_yes_is_a_confirmation_error() {
    // Arrange
    let actions = vec![Action::delete_child("Device/NAT/PortMappings/PortMapping")];
    let gate = WriteGate {
        dry_run: false,
        yes: false,
        what: "delete".to_owned(),
        requires_confirmation: false,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Delete,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(
        result,
        Err(CliError::Confirmation {
            message: "delete is destructive; re-run with --yes (or --dry-run to preview)"
                .to_owned(),
            actions: Some(json!([{
                "method": "deleteChild",
                "xpath": "Device/NAT/PortMappings/PortMapping",
            }])),
        })
    );
}

#[test]
fn test_write_gate_destructive_action_with_yes_passes() {
    // Arrange
    let actions = vec![Action::rpc(
        Some("Device"),
        "reboot",
        Some(json!({"source": "GUI"})),
    )];
    let gate = WriteGate {
        dry_run: false,
        yes: true,
        what: "reboot".to_owned(),
        requires_confirmation: false,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(result, Ok(None));
}

#[test]
fn test_write_gate_non_destructive_action_without_yes_passes() {
    // Arrange
    let actions = vec![Action::set_value("Device/Firewall/Config", json!("HIGH"))];
    let gate = WriteGate {
        dry_run: false,
        yes: false,
        what: "set".to_owned(),
        requires_confirmation: false,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(result, Ok(None));
}

#[test]
fn test_write_gate_batch_destructive_action_without_yes_is_a_confirmation_error() {
    // Arrange — the oracle's batch error carries no action list.
    let actions = vec![
        Action::set_value("Device/Firewall/Config", json!("HIGH")),
        Action::delete_child("Device/NAT/PortMappings/PortMapping"),
    ];
    // The kind, not the label, selects the batch message.
    let gate = WriteGate {
        dry_run: false,
        yes: false,
        what: "mixed batch".to_owned(),
        requires_confirmation: false,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Batch,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(
        result,
        Err(CliError::Confirmation {
            message: "batch contains destructive actions; re-run with --yes".to_owned(),
            actions: None,
        })
    );
}

#[test]
fn test_write_gate_rpc_delete_child_without_yes_passes() {
    // Arrange — `deleteChild` is not destructive for the `rpc` leaf
    // (`cli.py:433`).
    let actions = vec![Action::delete_child("Device/NAT/PortMappings/PortMapping")];
    let gate = WriteGate {
        dry_run: false,
        yes: false,
        what: "deleteChild".to_owned(),
        requires_confirmation: false,
        guarded_methods: &RPC_GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(result, Ok(None));
}

#[test]
fn test_write_gate_rpc_reboot_without_yes_is_a_confirmation_error() {
    // Arrange — the narrowed set still confirms `reboot`.
    let actions = vec![Action::rpc(
        Some("Device"),
        "reboot",
        Some(json!({"source": "GUI"})),
    )];
    let gate = WriteGate {
        dry_run: false,
        yes: false,
        what: "reboot".to_owned(),
        requires_confirmation: false,
        guarded_methods: &RPC_GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(
        result,
        Err(CliError::Confirmation {
            message: "reboot is destructive; re-run with --yes (or --dry-run to preview)"
                .to_owned(),
            actions: Some(json!([{
                "method": "reboot",
                "xpath": "Device",
                "parameters": {"source": "GUI"},
            }])),
        })
    );
}

#[test]
fn test_write_gate_rpc_reinitialize_without_yes_is_a_confirmation_error() {
    // Arrange — the other member of the narrowed set.
    let actions = vec![Action::rpc(Some("Device"), "reinitialize", Some(json!({})))];
    let gate = WriteGate {
        dry_run: false,
        yes: false,
        what: "reinitialize".to_owned(),
        requires_confirmation: false,
        guarded_methods: &RPC_GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(
        result,
        Err(CliError::Confirmation {
            message: "reinitialize is destructive; re-run with --yes (or --dry-run to preview)"
                .to_owned(),
            actions: Some(json!([{
                "method": "reinitialize",
                "xpath": "Device",
                "parameters": {},
            }])),
        })
    );
}

#[test]
fn test_write_gate_dry_run_without_show_secrets_redacts_the_secret_value() {
    // Arrange — a `setValue` under a secret-suffixed xpath carries the secret
    // as `parameters.value`, which key-suffix redaction cannot see.
    let actions = vec![Action::set_value(
        "Device/WiFi/SSIDs/SSID[Alias=\"PRIV1\"]/KeyPassphrase",
        json!("hunter2"),
    )];
    let gate = WriteGate {
        dry_run: true,
        yes: false,
        what: "wifi set".to_owned(),
        requires_confirmation: false,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(
        result,
        Ok(Some(json!({
            "dry_run": true,
            "actions": [{
                "method": "setValue",
                "xpath": "Device/WiFi/SSIDs/SSID[Alias=\"PRIV1\"]/KeyPassphrase",
                "parameters": {"value": "***"},
            }],
        })))
    );
}

#[test]
fn test_write_gate_dry_run_with_show_secrets_keeps_the_secret_value() {
    // Arrange — `--show-secrets` is the explicit opt-in to the real value.
    let actions = vec![Action::set_value(
        "Device/WiFi/SSIDs/SSID[Alias=\"PRIV1\"]/KeyPassphrase",
        json!("hunter2"),
    )];
    let gate = WriteGate {
        dry_run: true,
        yes: false,
        what: "wifi set".to_owned(),
        requires_confirmation: false,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Reveal,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(
        result,
        Ok(Some(json!({
            "dry_run": true,
            "actions": [{
                "method": "setValue",
                "xpath": "Device/WiFi/SSIDs/SSID[Alias=\"PRIV1\"]/KeyPassphrase",
                "parameters": {"value": "hunter2"},
            }],
        })))
    );
}

#[test]
fn test_write_payload_ok_without_parameters_is_just_ok() {
    // Arrange
    let outcomes = [write_outcome(
        "deleteChild",
        "Device/NAT/PortMappings/PortMapping",
        json!({}),
    )];

    // Act
    let payload = write_payload(&outcomes);

    // Assert
    assert_eq!(payload, Ok(json!({"ok": true})));
}

#[test]
fn test_write_payload_single_parameter_is_the_result() {
    // Arrange
    let outcomes = [write_outcome("reboot", "Device", json!({"source": "GUI"}))];

    // Act
    let payload = write_payload(&outcomes);

    // Assert
    assert_eq!(
        payload,
        Ok(json!({"ok": true, "result": {"source": "GUI"}}))
    );
}

#[test]
fn test_write_payload_two_parameters_are_a_result_list() {
    // Arrange
    let outcomes = [
        write_outcome("setValue", "Device/A", json!({"value": "a"})),
        write_outcome("setValue", "Device/B", json!({"value": "b"})),
    ];

    // Act
    let payload = write_payload(&outcomes);

    // Assert
    assert_eq!(
        payload,
        Ok(json!({"ok": true, "result": [{"value": "a"}, {"value": "b"}]}))
    );
}

#[test]
fn test_write_payload_failed_action_is_a_router_error() {
    // Arrange
    let outcomes = [failed_write_outcome("deleteChild", "Device/NoSuchChild")];

    // Act
    let payload = write_payload(&outcomes);

    // Assert
    assert_eq!(
        payload,
        Err(CliError::Api(ApiError::Router(RouterError {
            description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
            code: Some(16_777_221),
            xpath: Some("Device/NoSuchChild".to_owned()),
        })))
    );
}

#[test]
fn test_outcome_row_set_value_carries_its_parameters() {
    // Arrange
    let outcome = write_outcome("setValue", "Device/Firewall/Config", json!({}));

    // Act
    let row = outcome_row(&outcome);

    // Assert
    assert_eq!(
        row,
        json!({
            "method": "setValue",
            "xpath": "Device/Firewall/Config",
            "ok": true,
            "parameters": {},
        })
    );
}

#[test]
fn test_outcome_row_get_value_carries_its_value() {
    // Arrange
    let outcome = ok_outcome("Device/DeviceInfo", json!("UP"));

    // Act
    let row = outcome_row(&outcome);

    // Assert
    assert_eq!(
        row,
        json!({
            "method": "getValue",
            "xpath": "Device/DeviceInfo",
            "ok": true,
            "value": "UP",
        })
    );
}

#[test]
fn test_outcome_row_failed_action_carries_the_error() {
    // Arrange
    let outcome = failed_write_outcome("deleteChild", "Device/NoSuchChild");

    // Act
    let row = outcome_row(&outcome);

    // Assert
    assert_eq!(
        row,
        json!({
            "method": "deleteChild",
            "xpath": "Device/NoSuchChild",
            "ok": false,
            "error": {"code": 16_777_221, "description": "XMO_UNKNOWN_PATH_ERR"},
        })
    );
}

#[test]
fn test_outcome_row_rpc_without_an_xpath_renders_null() {
    // Arrange
    let outcome = ActionOutcome {
        method: "ping".to_owned(),
        xpath: None,
        ok: true,
        value: None,
        parameters: Some(json!({})),
        capability: None,
        error: None,
    };

    // Act
    let row = outcome_row(&outcome);

    // Assert
    assert_eq!(
        row,
        json!({"method": "ping", "xpath": null, "ok": true, "parameters": {}})
    );
}

#[test]
fn test_parse_kv_builds_auto_parsed_parameters() {
    // Arrange
    let pairs = ["Host=example.com".to_owned(), "Port=53".to_owned()];

    // Act
    let parameters = parse_kv(&pairs);

    // Assert
    assert_eq!(parameters, Ok(json!({"Host": "example.com", "Port": 53})));
}

#[test]
fn test_parse_kv_keeps_an_empty_value() {
    // Arrange
    let pairs = ["Host=".to_owned()];

    // Act
    let parameters = parse_kv(&pairs);

    // Assert
    assert_eq!(parameters, Ok(json!({"Host": ""})));
}

#[test]
fn test_parse_kv_rejects_a_pair_without_equals() {
    // Arrange
    let pairs = ["Host".to_owned()];

    // Act
    let parameters = parse_kv(&pairs);

    // Assert
    assert_eq!(
        parameters,
        Err(CliError::Usage("expected key=value, got Host".to_owned()))
    );
}

#[test]
fn test_parse_batch_actions_builds_every_action_kind() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let value = json!([
        {
            "method": "getValue",
            "xpath": "Device/DeviceInfo",
            "options": {"capability-flags": {"interface": true}},
        },
        {
            "method": "setValue",
            "xpath": "Device/X",
            "parameters": {"value": "5"},
            "options": {"write-option": true},
        },
        {
            "method": "addChild",
            "xpath": "Device/Hosts/Hosts",
            "parameters": {"value": {"Host": {}}, "uid": 3},
        },
        {"method": "deleteChild", "xpath": "Device/Y"},
        {"method": "nslookup", "xpath": "Device", "parameters": {"Host": "example.com"}},
    ]);

    // Act
    let actions = parse_batch_actions(&value)?;

    // Assert
    assert_eq!(
        serde_json::to_value(&actions)?,
        json!([
            {
                "method": "getValue",
                "xpath": "Device/DeviceInfo",
                "options": {"capability-flags": {"interface": true}},
            },
            {
                "method": "setValue",
                "xpath": "Device/X",
                "parameters": {"value": "5"},
                "options": {"write-option": true},
            },
            {
                "method": "addChild",
                "xpath": "Device/Hosts/Hosts",
                "parameters": {"value": {"Host": {}}, "uid": 3},
            },
            {"method": "deleteChild", "xpath": "Device/Y"},
            {"method": "nslookup", "xpath": "Device", "parameters": {"Host": "example.com"}},
        ])
    );
    Ok(())
}

#[test]
fn test_parse_batch_actions_rejects_a_non_array() {
    // Arrange
    let value = json!({"method": "setValue"});

    // Act
    let actions = parse_batch_actions(&value);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage(
            "batch input must be a JSON array of actions".to_owned()
        ))
    );
}

#[test]
fn test_parse_batch_actions_rejects_an_action_without_a_method() {
    // Arrange
    let value = json!([{"xpath": "Device/X"}]);

    // Act
    let actions = parse_batch_actions(&value);

    // Assert
    assert!(matches!(actions, Err(CliError::Usage(_))));
}

#[test]
fn test_parse_batch_actions_rejects_a_set_value_without_a_value() {
    // Arrange
    let value = json!([{"method": "setValue", "xpath": "Device/X"}]);

    // Act
    let actions = parse_batch_actions(&value);

    // Assert
    assert!(matches!(actions, Err(CliError::Usage(_))));
}

#[test]
fn test_action_method_names_every_action_variant() {
    // Arrange
    let actions = [
        Action::get_value("Device/X"),
        Action::set_value("Device/X", json!(1)),
        Action::add_child("Device/X", json!({}), None),
        Action::delete_child("Device/X"),
        Action::rpc(Some("Device"), "nslookup", None),
        Action::login("admin", false),
        Action::logout(),
    ];

    // Act
    let methods: Vec<&str> = actions.iter().map(action_method).collect();

    // Assert
    assert_eq!(
        methods,
        [
            "getValue",
            "setValue",
            "addChild",
            "deleteChild",
            "nslookup",
            "logIn",
            "logOut",
        ]
    );
}

// ---------------------------------------------------------------- RE8.P2 helpers

#[test]
fn test_quote_predicate_drops_double_quotes() {
    // Arrange
    let value = "a\"b";

    // Act
    let quoted = quote_predicate(value);

    // Assert
    assert_eq!(quoted, "\"ab\"");
}

#[test]
fn test_host_uid_returns_the_uid() {
    // Arrange
    let host = Device {
        uid: Some(7),
        ..Device::default()
    };

    // Act
    let uid = host_uid(&host);

    // Assert
    assert_eq!(uid, Ok(7));
}

#[test]
fn test_host_uid_missing_is_a_protocol_error() {
    // Arrange
    let host = Device::default();

    // Act
    let error = host_uid(&host).err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::Api(ApiError::Protocol(
            "host has no uid".to_owned()
        )))
    );
}

#[test]
fn test_host_ipv4_returns_the_address() {
    // Arrange
    let host = Device {
        ip_address: Some("192.0.2.10".to_owned()),
        ..Device::default()
    };

    // Act
    let address = host_ipv4(&host);

    // Assert
    assert_eq!(address, Ok("192.0.2.10"));
}

#[test]
fn test_host_ipv4_missing_is_a_protocol_error() {
    // Arrange
    let host = Device::default();

    // Act
    let error = host_ipv4(&host).err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::Api(ApiError::Protocol(
            "host has no IPv4 address".to_owned()
        )))
    );
}

#[test]
fn test_host_ipv4_empty_is_a_protocol_error() {
    // Arrange — an empty address is the other sentinel boundary.
    let host = Device {
        ip_address: Some(String::new()),
        ..Device::default()
    };

    // Act
    let error = host_ipv4(&host).err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::Api(ApiError::Protocol(
            "host has no IPv4 address".to_owned()
        )))
    );
}

#[test]
fn test_host_phys_address_returns_the_address() {
    // Arrange
    let host = Device {
        phys_address: Some("AA:BB:CC:00:00:01".to_owned()),
        ..Device::default()
    };

    // Act
    let address = host_phys_address(&host);

    // Assert
    assert_eq!(address, Ok("AA:BB:CC:00:00:01"));
}

#[test]
fn test_host_phys_address_missing_is_a_protocol_error() {
    // Arrange — a resolved host without `PhysAddress` must never send an empty
    // `Chaddr`.
    let host = Device::default();

    // Act
    let error = host_phys_address(&host).err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::Api(ApiError::Protocol(
            "host has no physical address".to_owned()
        )))
    );
}

#[test]
fn test_host_phys_address_empty_is_a_protocol_error() {
    // Arrange — an empty address is the other sentinel boundary.
    let host = Device {
        phys_address: Some(String::new()),
        ..Device::default()
    };

    // Act
    let error = host_phys_address(&host).err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::Api(ApiError::Protocol(
            "host has no physical address".to_owned()
        )))
    );
}

#[test]
fn test_mac_for_reservation_upper_cases_and_uses_colons() {
    // Arrange
    let mac = "aa-bb-cc-00-00-01";

    // Act
    let normalized = mac_for_reservation(mac);

    // Assert
    assert_eq!(normalized, "AA:BB:CC:00:00:01");
}

#[test]
fn test_is_ipv4_literal_accepts_a_dotted_quad() {
    // Arrange
    let text = "192.0.2.10";

    // Act
    let result = is_ipv4_literal(text);

    // Assert
    assert!(result);
}

#[test]
fn test_is_ipv4_literal_rejects_three_parts() {
    // Arrange
    let text = "192.0.2";

    // Act
    let result = is_ipv4_literal(text);

    // Assert
    assert!(!result);
}

#[test]
fn test_is_ipv4_literal_rejects_letters() {
    // Arrange
    let text = "a.b.c.d";

    // Act
    let result = is_ipv4_literal(text);

    // Assert
    assert!(!result);
}

#[test]
fn test_is_ipv4_literal_rejects_an_empty_octet() {
    // Arrange
    let text = "192..2.10";

    // Act
    let result = is_ipv4_literal(text);

    // Assert
    assert!(!result);
}

#[test]
fn test_is_ipv4_literal_rejects_five_parts() {
    // Arrange
    let text = "192.0.2.10.1";

    // Act
    let result = is_ipv4_literal(text);

    // Assert
    assert!(!result);
}

#[test]
fn test_parse_port_range_single_port_uses_it_for_both_bounds() {
    // Arrange
    let spec = "443";

    // Act
    let range = parse_port_range(spec);

    // Assert
    assert_eq!(range, Ok((443, 443)));
}

#[test]
fn test_parse_port_range_reads_a_range() {
    // Arrange
    let spec = "5000-5010";

    // Act
    let range = parse_port_range(spec);

    // Assert
    assert_eq!(range, Ok((5000, 5010)));
}

#[test]
fn test_parse_port_range_open_end_uses_the_start() {
    // Arrange
    let spec = "5000-";

    // Act
    let range = parse_port_range(spec);

    // Assert
    assert_eq!(range, Ok((5000, 5000)));
}

#[test]
fn test_parse_port_range_non_integer_is_usage() {
    // Arrange
    let spec = "web";

    // Act
    let error = parse_port_range(spec).err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::Usage("not an integer: web".to_owned()))
    );
}

/// Build one port-mapping array with the given aliases.
fn mapping_aliases(aliases: &[&str]) -> Value {
    Value::Array(
        aliases
            .iter()
            .map(|alias| json!({"Alias": alias}))
            .collect(),
    )
}

#[test]
fn test_next_portfw_number_after_one_rule_is_two() {
    // Arrange
    let mappings = mapping_aliases(&["PORTFW_RULE_1", "DMZ"]);

    // Act
    let number = next_portfw_number(&mappings);

    // Assert
    assert_eq!(number, 2);
}

#[test]
fn test_next_portfw_number_without_a_rule_is_one() {
    // Arrange
    let mappings = mapping_aliases(&["DMZ", "UPNP_1"]);

    // Act
    let number = next_portfw_number(&mappings);

    // Assert
    assert_eq!(number, 1);
}

#[test]
fn test_next_portfw_number_ignores_an_unparseable_alias() {
    // Arrange
    let mappings = mapping_aliases(&["PORTFW_RULE_x", "PORTFW_RULE_4"]);

    // Act
    let number = next_portfw_number(&mappings);

    // Assert
    assert_eq!(number, 5);
}

/// Build the default `portfw add` options.
fn add_options() -> PortfwAddOptions {
    PortfwAddOptions {
        ip: "192.0.2.10".to_owned(),
        ext_port: "443".to_owned(),
        proto: "BOTH".to_owned(),
        ..PortfwAddOptions::default()
    }
}

#[test]
fn test_portfw_rule_projects_the_oracle_fields() {
    // Arrange
    let options = add_options();
    let mappings = mapping_aliases(&["PORTFW_RULE_1"]);

    // Act
    let rule = portfw_rule("192.0.2.10", &options, &mappings);

    // Assert
    assert_eq!(
        rule,
        Ok(json!({
            "Enable": true,
            "Service": "",
            "Protocol": "BOTH",
            "RemoteHost": "",
            "InternalClient": "192.0.2.10",
            "ExternalPort": 443,
            "ExternalPortEndRange": 443,
            "InternalPort": 443,
            "ExternalInterface": "Device/IP/Interfaces/Interface[IP_DATA]",
            "Alias": "PORTFW_RULE_2",
        }))
    );
}

#[test]
fn test_portfw_rule_defaults_the_internal_port_to_the_start() {
    // Arrange
    let options = PortfwAddOptions {
        ext_port: "5000-5010".to_owned(),
        ..add_options()
    };

    // Act
    let rule = portfw_rule("192.0.2.10", &options, &Value::Array(Vec::new()));

    // Assert
    assert_eq!(
        rule.map(|rule| rule.get("InternalPort").cloned()),
        Ok(Some(json!(5000)))
    );
}

#[test]
fn test_portfw_rule_keeps_an_explicit_internal_port() {
    // Arrange
    let options = PortfwAddOptions {
        int_port: Some(8443),
        ..add_options()
    };

    // Act
    let rule = portfw_rule("192.0.2.10", &options, &Value::Array(Vec::new()));

    // Assert
    assert_eq!(
        rule.map(|rule| rule.get("InternalPort").cloned()),
        Ok(Some(json!(8443)))
    );
}

#[test]
fn test_portfw_rule_omits_an_empty_description() {
    // Arrange
    let options = add_options();

    // Act
    let rule = portfw_rule("192.0.2.10", &options, &Value::Array(Vec::new()));

    // Assert
    assert_eq!(rule.map(|rule| rule.get("Description").cloned()), Ok(None));
}

#[test]
fn test_portfw_rule_keeps_a_description() {
    // Arrange
    let options = PortfwAddOptions {
        desc: "web".to_owned(),
        ..add_options()
    };

    // Act
    let rule = portfw_rule("192.0.2.10", &options, &Value::Array(Vec::new()));

    // Assert
    assert_eq!(
        rule.map(|rule| rule.get("Description").cloned()),
        Ok(Some(json!("web")))
    );
}

#[test]
fn test_portfw_rule_disabled_and_upper_cases_the_proto() {
    // Arrange
    let options = PortfwAddOptions {
        proto: "tcp".to_owned(),
        disabled: true,
        ..add_options()
    };

    // Act
    let rule = portfw_rule("192.0.2.10", &options, &Value::Array(Vec::new()));

    // Assert
    assert_eq!(
        rule.map(|rule| (rule.get("Enable").cloned(), rule.get("Protocol").cloned())),
        Ok((Some(json!(false)), Some(json!("TCP"))))
    );
}

#[test]
fn test_wifi_set_actions_sends_only_the_supplied_parameters() {
    // Arrange
    let options = WifiSetOptions {
        ssid: Some("home".to_owned()),
        ..WifiSetOptions::default()
    };

    // Act
    let actions = wifi_set_actions("WL_PRIV_5G", "PRIV1", &options);

    // Assert
    assert_eq!(
        actions,
        [Action::set_value(
            "Device/WiFi/SSIDs/SSID[Alias=\"WL_PRIV_5G\"]/SSID",
            json!("home")
        )]
    );
}

#[test]
fn test_wifi_set_actions_builds_every_option() {
    // Arrange
    let options = WifiSetOptions {
        ssid: Some("home".to_owned()),
        password: Some("secret".to_owned()),
        security: Some("wpa2_personal".to_owned()),
        enable: Some(true),
        hidden: Some(true),
        isolation: Some(false),
        wps: Some(true),
        ..WifiSetOptions::default()
    };

    // Act
    let actions = wifi_set_actions("WL_PRIV_5G", "PRIV1", &options);

    // Assert
    let ssid = "Device/WiFi/SSIDs/SSID[Alias=\"WL_PRIV_5G\"]";
    let ap = "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]";
    assert_eq!(
        actions,
        [
            Action::set_value(&format!("{ssid}/SSID"), json!("home")),
            Action::set_value(&format!("{ap}/Security/KeyPassphrase"), json!("secret")),
            Action::set_value(
                &format!("{ap}/Security/ModeEnabled"),
                json!("WPA2_PERSONAL")
            ),
            Action::set_value(&format!("{ssid}/Enable"), json!(true)),
            Action::set_value(&format!("{ap}/SSIDAdvertisementEnabled"), json!(false)),
            Action::set_value(&format!("{ap}/IsolationEnable"), json!(false)),
            Action::set_value(&format!("{ap}/WPS/Enable"), json!(true)),
        ]
    );
}

#[test]
fn test_wifi_set_actions_empty_options_is_empty() {
    // Arrange
    let options = WifiSetOptions::default();

    // Act
    let actions = wifi_set_actions("WL_PRIV_5G", "PRIV1", &options);

    // Assert
    assert_eq!(actions, []);
}

#[test]
fn test_radio_set_actions_auto_channel_sets_the_auto_flag() {
    // Arrange
    let options = WifiRadioSetOptions {
        channel: Some("auto".to_owned()),
        ..WifiRadioSetOptions::default()
    };

    // Act
    let actions = radio_set_actions("RADIO5G", &options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![Action::set_value(
            "Device/WiFi/Radios/Radio[Alias=\"RADIO5G\"]/AutoChannelEnable",
            json!(true)
        )])
    );
}

#[test]
fn test_radio_set_actions_numeric_channel_clears_the_auto_flag() {
    // Arrange
    let options = WifiRadioSetOptions {
        channel: Some("36".to_owned()),
        ..WifiRadioSetOptions::default()
    };

    // Act
    let actions = radio_set_actions("RADIO5G", &options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![
            Action::set_value(
                "Device/WiFi/Radios/Radio[Alias=\"RADIO5G\"]/AutoChannelEnable",
                json!(false)
            ),
            Action::set_value(
                "Device/WiFi/Radios/Radio[Alias=\"RADIO5G\"]/Channel",
                json!(36)
            ),
        ])
    );
}

#[test]
fn test_radio_set_actions_non_integer_channel_is_usage() {
    // Arrange
    let options = WifiRadioSetOptions {
        channel: Some("wide".to_owned()),
        ..WifiRadioSetOptions::default()
    };

    // Act
    let error = radio_set_actions("RADIO5G", &options).err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::Usage("not an integer: wide".to_owned()))
    );
}

#[test]
fn test_radio_set_actions_bandwidth_enable_and_power() {
    // Arrange
    let options = WifiRadioSetOptions {
        bandwidth: Some("80mhz".to_owned()),
        enable: Some(false),
        power: Some(-1),
        ..WifiRadioSetOptions::default()
    };

    // Act
    let actions = radio_set_actions("RADIO5G", &options);

    // Assert
    let radio = "Device/WiFi/Radios/Radio[Alias=\"RADIO5G\"]";
    assert_eq!(
        actions,
        Ok(vec![
            Action::set_value(
                &format!("{radio}/OperatingChannelBandwidth"),
                json!("80MHZ")
            ),
            Action::set_value(&format!("{radio}/Enable"), json!(false)),
            Action::set_value(&format!("{radio}/TransmitPower"), json!(-1)),
        ])
    );
}

#[test]
fn test_radio_set_actions_empty_options_is_empty() {
    // Arrange
    let options = WifiRadioSetOptions::default();

    // Act
    let actions = radio_set_actions("RADIO5G", &options);

    // Assert
    assert_eq!(actions, Ok(Vec::new()));
}

#[test]
fn test_dhcp_set_actions_projects_every_option() {
    // Arrange
    let options = DhcpSetOptions {
        enable: Some(true),
        start: Some("192.0.2.100".to_owned()),
        end: Some("192.0.2.200".to_owned()),
        lease_time: Some(3600),
        dns: Some("192.0.2.53".to_owned()),
        domain: Some("example.test".to_owned()),
    };
    let pool = r#"Device/DHCPv4/Server/Pools/Pool[Alias="DEFAULT_POOL"]"#;

    // Act
    let actions = dhcp_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        [
            Action::set_value("Device/DHCPv4/Server/Enable", json!(true)),
            Action::set_value(&format!("{pool}/MinAddress"), json!("192.0.2.100")),
            Action::set_value(&format!("{pool}/MaxAddress"), json!("192.0.2.200")),
            Action::set_value(&format!("{pool}/LeaseTime"), json!(3600)),
            Action::set_value(&format!("{pool}/DNSServers"), json!("192.0.2.53")),
            Action::set_value(&format!("{pool}/DomainName"), json!("example.test")),
        ]
    );
}

#[test]
fn test_dhcp_set_actions_empty_options_is_empty() {
    // Arrange
    let options = DhcpSetOptions::default();

    // Act
    let actions = dhcp_set_actions(&options);

    // Assert
    assert_eq!(actions, []);
}

#[test]
fn test_ddns_set_actions_projects_every_option() {
    // Arrange
    let options = DdnsSetOptions {
        enable: Some(true),
        service: Some("dyndns".to_owned()),
        username: Some("user".to_owned()),
        password: Some("secret".to_owned()),
        hostname: Some("home.example".to_owned()),
    };
    let client = r#"Device/Services/DynamicDNS/Clients/Client[@uid="1"]"#;

    // Act
    let actions = ddns_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        [
            Action::set_value(
                &format!("{client}/ServiceReference"),
                json!("Device/Services/DynamicDNS/Services/Service[Name='dyndns']")
            ),
            Action::set_value(&format!("{client}/Username"), json!("user")),
            Action::set_value(&format!("{client}/Password"), json!("secret")),
            Action::set_value(
                &format!("{client}/Hostnames/Hostname[@uid=\"1\"]/Name"),
                json!("home.example")
            ),
            Action::set_value(&format!("{client}/Enable"), json!(true)),
        ]
    );
}

#[test]
fn test_ddns_set_actions_empty_options_is_empty() {
    // Arrange
    let options = DdnsSetOptions::default();

    // Act
    let actions = ddns_set_actions(&options);

    // Assert
    assert_eq!(actions, []);
}

/// Build one static-address array.
fn reservations() -> Value {
    json!([
        {"Alias": "RES_1", "Chaddr": "AA:BB:CC:00:00:01", "Yiaddr": "192.0.2.50"},
        {"Alias": "RES_2", "Chaddr": "AA:BB:CC:00:00:02", "Yiaddr": "192.0.2.51"},
    ])
}

#[test]
fn test_find_reservation_matches_the_alias() {
    // Arrange
    let addresses = reservations();

    // Act
    let found = find_reservation("RES_2", &addresses);

    // Assert
    assert_eq!(
        found.and_then(|address| address.get("Yiaddr").cloned()),
        Some(json!("192.0.2.51"))
    );
}

#[test]
fn test_find_reservation_matches_the_ip() {
    // Arrange
    let addresses = reservations();

    // Act
    let found = find_reservation("192.0.2.50", &addresses);

    // Assert
    assert_eq!(
        found.and_then(|address| address.get("Alias").cloned()),
        Some(json!("RES_1"))
    );
}

#[test]
fn test_find_reservation_matches_the_normalized_mac() {
    // Arrange
    let addresses = reservations();

    // Act
    let found = find_reservation("aa-bb-cc-00-00-02", &addresses);

    // Assert
    assert_eq!(
        found.and_then(|address| address.get("Alias").cloned()),
        Some(json!("RES_2"))
    );
}

#[test]
fn test_find_reservation_miss_is_none() {
    // Arrange
    let addresses = reservations();

    // Act
    let found = find_reservation("nobody", &addresses);

    // Assert
    assert_eq!(found, None);
}

#[test]
fn test_reservation_xpath_quotes_the_alias() {
    // Arrange
    let alias = "RES_1";

    // Act
    let xpath = reservation_xpath(alias);

    // Assert
    assert_eq!(
        xpath,
        r#"Device/DHCPv4/Server/Pools/Pool[Alias="DEFAULT_POOL"]/StaticAddresses/StaticAddress[Alias="RES_1"]"#
    );
}

#[test]
fn test_static_addresses_xpath_appends_the_list() {
    // Arrange and Act
    let xpath = static_addresses_xpath();

    // Assert
    assert_eq!(
        xpath,
        r#"Device/DHCPv4/Server/Pools/Pool[Alias="DEFAULT_POOL"]/StaticAddresses"#
    );
}

#[test]
fn test_reserve_action_wraps_the_static_address() {
    // Arrange
    let mac = "AA:BB:CC:00:00:01";
    let ip = "192.0.2.50";

    // Act
    let action = reserve_action(mac, ip);

    // Assert
    assert_eq!(
        action,
        Action::add_child(
            r#"Device/DHCPv4/Server/Pools/Pool[Alias="DEFAULT_POOL"]/StaticAddresses"#,
            json!({"StaticAddress": {"Enable": true, "Yiaddr": ip, "Chaddr": mac}}),
            None
        )
    );
}

/// Build one firewall interface list.
fn firewall_interfaces() -> Value {
    json!([
        {
            "uid": 1,
            "Interface": "Device/IP/Interfaces/Interface[Alias=\"IP_DATA\"]",
            "RespondToPing4": false,
            "RespondToPing6": true,
        },
        {
            "uid": 2,
            "Interface": "Device/IP/Interfaces/Interface[Alias=\"IP_BR_LAN\"]",
            "RespondToPing4": true,
            "RespondToPing6": false,
        },
    ])
}

#[test]
fn test_firewall_interface_uid_matches_the_alias() {
    // Arrange
    let interfaces = firewall_interfaces();

    // Act
    let uid = firewall_interface_uid(&interfaces, "IP_DATA");

    // Assert
    assert_eq!(uid, Ok(1));
}

#[test]
fn test_firewall_interface_uid_miss_is_not_found() {
    // Arrange
    let interfaces = firewall_interfaces();

    // Act
    let error = firewall_interface_uid(&interfaces, "nope").err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::NotFound {
            what: "firewall interface".to_owned(),
            ident: "nope".to_owned(),
        })
    );
}

#[test]
fn test_firewall_interface_uid_missing_uid_is_a_protocol_error() {
    // Arrange
    let interfaces = json!([{"Interface": "Device/IP/Interfaces/Interface[Alias=\"IP_DATA\"]"}]);

    // Act
    let error = firewall_interface_uid(&interfaces, "IP_DATA").err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::Api(ApiError::Protocol(
            "firewall interface has no uid".to_owned()
        )))
    );
}

#[test]
fn test_firewall_ping_action_v4_sets_respond_to_ping4() {
    // Arrange and Act
    let action = firewall_ping_action(1, true, false);

    // Assert
    assert_eq!(
        action,
        Action::set_value(
            "Device/Firewall/Interfaces/Interface[@uid=\"1\"]/RespondToPing4",
            json!(true)
        )
    );
}

#[test]
fn test_firewall_ping_action_v6_sets_respond_to_ping6() {
    // Arrange and Act
    let action = firewall_ping_action(2, false, true);

    // Assert
    assert_eq!(
        action,
        Action::set_value(
            "Device/Firewall/Interfaces/Interface[@uid=\"2\"]/RespondToPing6",
            json!(false)
        )
    );
}

#[test]
fn test_interface_reference_formats_a_number() {
    // Arrange
    let value = json!(4);

    // Act
    let reference = interface_reference(&value);

    // Assert
    assert_eq!(reference, "Device.IP.Interface.4");
}

#[test]
fn test_interface_reference_formats_a_string() {
    // Arrange
    let value = json!("7");

    // Act
    let reference = interface_reference(&value);

    // Assert
    assert_eq!(reference, "Device.IP.Interface.7");
}

#[test]
fn test_interface_uid_xpath_quotes_the_alias() {
    // Arrange
    let iface = "IP_DATA";

    // Act
    let xpath = interface_uid_xpath(iface);

    // Assert
    assert_eq!(
        xpath,
        "Device/IP/Interfaces/Interface[Alias=\"IP_DATA\"]/@uid"
    );
}

#[test]
fn test_diag_ping_parameters_projects_the_oracle_fields() {
    // Arrange and Act
    let parameters = diag_ping_parameters("example.com", 4, "<IP_DATA>");

    // Assert
    assert_eq!(
        parameters,
        json!({
            "Host": "example.com",
            "Count": 4,
            "Protocol": "AUTO",
            "Interface": "<IP_DATA>",
        })
    );
}

#[test]
fn test_diag_traceroute_parameters_projects_the_oracle_fields() {
    // Arrange and Act
    let parameters = diag_traceroute_parameters("example.com", 3, "Device.IP.Interface.4");

    // Assert
    assert_eq!(
        parameters,
        json!({
            "Host": "example.com",
            "Protocol": "AUTO",
            "Count": 3,
            "Interface": "Device.IP.Interface.4",
        })
    );
}

#[test]
fn test_diag_rpc_action_ping_uses_the_ping_parameters() {
    // Arrange
    let probe = DiagProbe {
        host: "example.com".to_owned(),
        count: 4,
        iface: "IP_DATA".to_owned(),
    };

    // Act
    let action = diag_rpc_action("ping", &probe, "<IP_DATA>");

    // Assert
    assert_eq!(
        action,
        Action::rpc(
            Some("Device"),
            "ping",
            Some(diag_ping_parameters("example.com", 4, "<IP_DATA>"))
        )
    );
}

#[test]
fn test_diag_rpc_action_traceroute_uses_the_trace_parameters() {
    // Arrange
    let probe = DiagProbe {
        host: "example.com".to_owned(),
        count: 3,
        iface: "IP_DATA".to_owned(),
    };

    // Act
    let action = diag_rpc_action("traceRoute", &probe, "<IP_DATA>");

    // Assert
    assert_eq!(
        action,
        Action::rpc(
            Some("Device"),
            "traceRoute",
            Some(diag_traceroute_parameters("example.com", 3, "<IP_DATA>"))
        )
    );
}

#[test]
fn test_dmz_set_actions_sets_the_client_and_enables() {
    // Arrange
    let ip = json!("192.0.2.20");

    // Act
    let actions = dmz_set_actions(ip);

    // Assert
    assert_eq!(
        actions,
        [
            Action::set_value(
                "Device/NAT/PortMappings/PortMapping[Service=\"DMZ\"]/InternalClient",
                json!("192.0.2.20")
            ),
            Action::set_value(
                "Device/NAT/PortMappings/PortMapping[Service=\"DMZ\"]/Enable",
                json!(true)
            ),
        ]
    );
}

#[test]
fn test_dmz_off_actions_disables_the_dmz() {
    // Arrange and Act
    let actions = dmz_off_actions();

    // Assert
    assert_eq!(
        actions,
        [Action::set_value(
            "Device/NAT/PortMappings/PortMapping[Service=\"DMZ\"]/Enable",
            json!(false)
        )]
    );
}

#[test]
fn test_upnp_on_actions_enables_both_leaves() {
    // Arrange and Act
    let actions = upnp_on_actions();

    // Assert
    assert_eq!(
        actions,
        [
            Action::set_value("Device/UPnP/Device/Enable", json!(true)),
            Action::set_value("Device/UPnP/Device/UPnPIGD", json!(true)),
        ]
    );
}

#[test]
fn test_upnp_off_actions_disables_both_leaves() {
    // Arrange and Act
    let actions = upnp_off_actions();

    // Assert
    assert_eq!(
        actions,
        [
            Action::set_value("Device/UPnP/Device/UPnPIGD", json!(false)),
            Action::set_value("Device/UPnP/Device/Enable", json!(false)),
        ]
    );
}

#[test]
fn test_portfw_uid_actions_enable_sets_the_flag() {
    // Arrange
    let uids = [1, 3];

    // Act
    let actions = portfw_uid_actions(&uids, true);

    // Assert
    assert_eq!(
        actions,
        [
            Action::set_value(
                "Device/NAT/PortMappings/PortMapping[@uid=\"1\"]/Enable",
                json!(true)
            ),
            Action::set_value(
                "Device/NAT/PortMappings/PortMapping[@uid=\"3\"]/Enable",
                json!(true)
            ),
        ]
    );
}

#[test]
fn test_portfw_uid_actions_disable_clears_the_flag() {
    // Arrange
    let uids = [2];

    // Act
    let actions = portfw_uid_actions(&uids, false);

    // Assert
    assert_eq!(
        actions,
        [Action::set_value(
            "Device/NAT/PortMappings/PortMapping[@uid=\"2\"]/Enable",
            json!(false)
        )]
    );
}

// ---------------------------------------------------------------- RE8.P3 system writes

#[test]
fn test_leds_set_action_on_clears_power_saving() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — `on` means the LEDs are lit, so power saving is false
    // (`cli.py:1493`).
    let action = leds_set_action(false);

    // Assert
    assert_eq!(
        serde_json::to_value(&action)?,
        json!({
            "method": "setValue",
            "xpath": "Device/Managers/Led/LedPowerSaving",
            "parameters": {"value": false},
        })
    );
    Ok(())
}

#[test]
fn test_leds_set_action_off_sets_power_saving() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — `off` dims the LEDs, so power saving is true (`cli.py:1493`).
    let action = leds_set_action(true);

    // Assert
    assert_eq!(
        serde_json::to_value(&action)?,
        json!({
            "method": "setValue",
            "xpath": "Device/Managers/Led/LedPowerSaving",
            "parameters": {"value": true},
        })
    );
    Ok(())
}

#[test]
fn test_factory_reset_action_without_mode_sends_empty_parameters()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange and Act
    let action = factory_reset_action(None);

    // Assert
    assert_eq!(
        serde_json::to_string(&action)?,
        r#"{"method":"reinitialize","xpath":"Device","parameters":{}}"#
    );
    Ok(())
}

#[test]
fn test_factory_reset_action_with_mode_sends_restore_mode() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange and Act
    let action = factory_reset_action(Some("Services"));

    // Assert
    assert_eq!(
        serde_json::to_value(&action)?,
        json!({
            "method": "reinitialize",
            "xpath": "Device",
            "parameters": {"RestoreMode": "Services"},
        })
    );
    Ok(())
}

#[test]
fn test_factory_reset_action_with_blank_mode_sends_empty_parameters()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the oracle treats an empty mode as absent (`cli.py:1636`).
    let action = factory_reset_action(Some(""));

    // Assert
    assert_eq!(
        serde_json::to_value(&action)?,
        json!({
            "method": "reinitialize",
            "xpath": "Device",
            "parameters": {},
        })
    );
    Ok(())
}

#[test]
fn test_password_action_with_old_password_sends_both() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange and Act
    let action = password_action("admin", Some("old-pass"), "new-pass");

    // Assert
    assert_eq!(
        serde_json::to_value(&action)?,
        json!({
            "method": "changeClearPassword",
            "xpath": "Device/UserAccounts/Users/User[Login=\"admin\"]",
            "parameters": {
                "OldPassword": "old-pass",
                "NewPassword": "new-pass",
            },
        })
    );
    Ok(())
}

#[test]
fn test_password_action_without_old_password_sends_null_old()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a run with no configured password keeps the oracle's `None`
    // (`cli.py:1651-1659`).
    let action = password_action("admin", None, "new-pass");

    // Assert
    assert_eq!(
        serde_json::to_value(&action)?,
        json!({
            "method": "changeClearPassword",
            "xpath": "Device/UserAccounts/Users/User[Login=\"admin\"]",
            "parameters": {
                "OldPassword": null,
                "NewPassword": "new-pass",
            },
        })
    );
    Ok(())
}

#[test]
fn test_password_action_drops_a_double_quote_from_the_user()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange and Act — the oracle strips a double quote (`cli.py:155-157`).
    let action = password_action("ad\"min", None, "new-pass");

    // Assert
    assert_eq!(
        serde_json::to_value(&action)?.pointer("/xpath").cloned(),
        Some(json!("Device/UserAccounts/Users/User[Login=\"admin\"]"))
    );
    Ok(())
}

#[test]
fn test_reboot_action_matches_the_rt06_dry_run_shape() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange and Act
    let action = reboot_action();

    // Assert — the exact bytes of the single action in the RT06 capture.
    assert_eq!(
        serde_json::to_string(&action)?,
        r#"{"method":"reboot","xpath":"Device","parameters":{"source":"GUI"}}"#
    );
    Ok(())
}

#[test]
fn test_write_gate_forced_confirmation_without_yes_blocks_a_safe_method() {
    // Arrange — `system password` gates regardless of the method
    // (`cli.py:1653-1664`).
    let actions = vec![Action::rpc(
        Some("Device/UserAccounts/Users/User[Login=\"admin\"]"),
        "changeClearPassword",
        Some(json!({"OldPassword": "old", "NewPassword": "new"})),
    )];
    let gate = WriteGate {
        dry_run: false,
        yes: false,
        what: "password change".to_owned(),
        requires_confirmation: true,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert — the confirmation envelope never carries a cleartext secret.
    assert_eq!(
        result,
        Err(CliError::Confirmation {
            message: "password change is destructive; re-run with --yes (or --dry-run to preview)"
                .to_owned(),
            actions: Some(json!([{
                "method": "changeClearPassword",
                "xpath": "Device/UserAccounts/Users/User[Login=\"admin\"]",
                "parameters": {"OldPassword": "***", "NewPassword": "***"},
            }])),
        })
    );
}

#[test]
fn test_write_gate_confirmation_redacts_nested_secret_keys_at_every_depth() {
    // Arrange — a secret key must be redacted inside a nested object and array.
    let actions = vec![Action::rpc(
        Some("Device"),
        "set",
        Some(json!({
            "Profile": {"Password": "p", "Tokens": [{"Token": "t"}]},
            "Keep": "v",
        })),
    )];
    let gate = WriteGate {
        dry_run: false,
        yes: false,
        what: "set".to_owned(),
        requires_confirmation: true,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(
        result,
        Err(CliError::Confirmation {
            message: "set is destructive; re-run with --yes (or --dry-run to preview)".to_owned(),
            actions: Some(json!([{
                "method": "set",
                "xpath": "Device",
                "parameters": {
                    "Profile": {"Password": "***", "Tokens": [{"Token": "***"}]},
                    "Keep": "v",
                },
            }])),
        })
    );
}

#[test]
fn test_write_gate_forced_confirmation_with_yes_passes() {
    // Arrange
    let actions = vec![Action::rpc(
        Some("Device/UserAccounts/Users/User[Login=\"admin\"]"),
        "changeClearPassword",
        Some(json!({"OldPassword": "old", "NewPassword": "new"})),
    )];
    let gate = WriteGate {
        dry_run: false,
        yes: true,
        what: "password change".to_owned(),
        requires_confirmation: true,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(result, Ok(None));
}

#[test]
fn test_write_gate_forced_confirmation_dry_run_previews_before_the_yes_check() {
    // Arrange
    let actions = vec![Action::rpc(Some("Device"), "reinitialize", Some(json!({})))];
    let gate = WriteGate {
        dry_run: true,
        yes: false,
        what: "factory reset".to_owned(),
        requires_confirmation: true,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(
        result,
        Ok(Some(json!({
            "dry_run": true,
            "actions": [{
                "method": "reinitialize",
                "xpath": "Device",
                "parameters": {},
            }],
        })))
    );
}

#[test]
fn test_redact_xpath_secrets_handles_every_action_shape() {
    // Arrange — every `continue` arm and both secret-value branches.
    let mut actions = json!([
        "not an action",
        {"method": "deleteChild", "xpath": "Device/NAT/PortMappings"},
        {"method": "setValue", "xpath": "Device/Firewall/Config", "parameters": {"value": "keep"}},
        {"method": "setValue", "xpath": "Device/Users/User/Password"},
        {"method": "setValue", "xpath": "Device/Users/User/Secret", "parameters": {}},
        {"method": "setValue", "xpath": "Device/Users/User/Key", "parameters": {"value": "hide"}},
    ]);

    // Act
    redact_xpath_secrets(&mut actions);

    // Assert
    assert_eq!(
        actions,
        json!([
            "not an action",
            {"method": "deleteChild", "xpath": "Device/NAT/PortMappings"},
            {"method": "setValue", "xpath": "Device/Firewall/Config", "parameters": {"value": "keep"}},
            {"method": "setValue", "xpath": "Device/Users/User/Password"},
            {"method": "setValue", "xpath": "Device/Users/User/Secret", "parameters": {}},
            {"method": "setValue", "xpath": "Device/Users/User/Key", "parameters": {"value": "***"}},
        ])
    );
}

#[test]
fn test_redact_xpath_secrets_ignores_a_non_array() {
    // Arrange — the serializer always returns an array; the guard stays typed.
    let mut value = json!("not an action list");

    // Act
    redact_xpath_secrets(&mut value);

    // Assert
    assert_eq!(value, json!("not an action list"));
}

/// Assert that the CLI crate never references the daemon crate.
///
/// `CODE_STRUCTURE.md` makes the dependency one-way: `sagemcom-cli` and
/// `sagemcom-daemon` both depend on `sagemcom-config`, and neither binary
/// depends on the other. Reading this crate's own sources fails here when a
/// future change reintroduces the edge.
#[test]
fn test_cli_sources_never_reference_the_daemon_crate() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — spell the forbidden token in two halves so this test does not
    // match its own source.
    let needle = concat!("sagemcom", "_daemon");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut directories = vec![root];
    let mut offenders = Vec::new();

    // Act
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(directory)? {
            let path = entry?.path();
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().and_then(std::ffi::OsStr::to_str) == Some("rs")
                && std::fs::read_to_string(&path)?.contains(needle)
            {
                offenders.push(path);
            }
        }
    }

    // Assert
    assert!(
        offenders.is_empty(),
        "the CLI crate must not reference {needle}: {offenders:?}"
    );
    Ok(())
}

// -------------------------------------------- additional modem controls (Phase 4A)

/// Build one band-steering wire object holding every model leaf.
fn band_steering_wire() -> Value {
    json!({
        "Enable": true,
        "Status": "DISABLED",
        "BsdParameters": {
            "BsdScheme": 2,
            "BSSTransition": true,
            "LegacyBandSteering": true,
            "BounceDetection": {
                "WindowTime": 180,
                "Counts": 2,
                "DwellTime": 1800,
            },
            "PhyRate": 0,
            "AirtimeSlowestLink": 0,
            "MessageLevelDebug": false,
        },
    })
}

#[test]
fn test_band_steering_row_projects_the_wire_fields() {
    // Arrange
    let steering = band_steering_wire();

    // Act
    let row = band_steering_row(&steering);

    // Assert
    assert_eq!(
        row,
        json!({
            "enable": true,
            "status": "DISABLED",
            "bsd_scheme": 2,
            "bss_transition": true,
            "legacy_band_steering": true,
            "bounce_detection": {
                "window_time": 180,
                "counts": 2,
                "dwell_time": 1800,
            },
            "phy_rate": 0,
            "airtime_slowest_link": 0,
            "message_level_debug": false,
        })
    );
}

#[test]
fn test_band_steering_row_missing_sections_are_null() {
    // Arrange
    let steering = json!({"Enable": false});

    // Act
    let row = band_steering_row(&steering);

    // Assert
    assert_eq!(
        row,
        json!({
            "enable": false,
            "status": null,
            "bsd_scheme": null,
            "bss_transition": null,
            "legacy_band_steering": null,
            "bounce_detection": {
                "window_time": null,
                "counts": null,
                "dwell_time": null,
            },
            "phy_rate": null,
            "airtime_slowest_link": null,
            "message_level_debug": null,
        })
    );
}

#[test]
fn test_band_steering_set_actions_builds_every_option_in_order() {
    // Arrange
    let options = WifiSteeringOptions {
        enable: Some(true),
        bsd_scheme: Some("2".to_owned()),
        bss_transition: Some(true),
        legacy_band_steering: Some(false),
        bounce_window: Some("180".to_owned()),
        bounce_counts: Some("2".to_owned()),
        bounce_dwell: Some("1800".to_owned()),
        phy_rate: Some("0".to_owned()),
        slowest_link_airtime: Some("0".to_owned()),
        debug: Some(true),
    };

    // Act
    let actions = band_steering_set_actions(&options);

    // Assert
    let root = "Device/WiFi/BandSteering";
    let bsd = format!("{root}/BsdParameters");
    let bounce = format!("{bsd}/BounceDetection");
    assert_eq!(
        actions,
        Ok(vec![
            Action::set_value(&format!("{root}/Enable"), json!(true)),
            Action::set_value(&format!("{bsd}/BsdScheme"), json!(2)),
            Action::set_value(&format!("{bsd}/BSSTransition"), json!(true)),
            Action::set_value(&format!("{bsd}/LegacyBandSteering"), json!(false)),
            Action::set_value(&format!("{bounce}/WindowTime"), json!(180)),
            Action::set_value(&format!("{bounce}/Counts"), json!(2)),
            Action::set_value(&format!("{bounce}/DwellTime"), json!(1800)),
            Action::set_value(&format!("{bsd}/PhyRate"), json!(0)),
            Action::set_value(&format!("{bsd}/AirtimeSlowestLink"), json!(0)),
            Action::set_value(&format!("{bsd}/MessageLevelDebug"), json!(true)),
        ])
    );
}

#[test]
fn test_band_steering_set_actions_disable_sets_false() {
    // Arrange
    let options = WifiSteeringOptions {
        enable: Some(false),
        ..WifiSteeringOptions::default()
    };

    // Act
    let actions = band_steering_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![Action::set_value(
            "Device/WiFi/BandSteering/Enable",
            json!(false)
        )])
    );
}

#[test]
fn test_band_steering_set_actions_empty_options_is_empty() {
    // Arrange
    let options = WifiSteeringOptions::default();

    // Act
    let actions = band_steering_set_actions(&options);

    // Assert
    assert_eq!(actions, Ok(Vec::new()));
}

#[test]
fn test_band_steering_set_actions_negative_number_is_usage() {
    // Arrange
    let options = WifiSteeringOptions {
        bsd_scheme: Some("-1".to_owned()),
        ..WifiSteeringOptions::default()
    };

    // Act
    let actions = band_steering_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("not an unsigned integer: -1".to_owned()))
    );
}

#[test]
fn test_wifi_set_actions_builds_wmm_uapsd_and_direct_multicast() {
    // Arrange
    let options = WifiSetOptions {
        wmm: Some(false),
        uapsd: Some(true),
        direct_multicast: Some(false),
        ..WifiSetOptions::default()
    };

    // Act
    let actions = wifi_set_actions("WL_PRIV_5G", "PRIV1", &options);

    // Assert
    let ap = "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]";
    assert_eq!(
        actions,
        [
            Action::set_value(&format!("{ap}/WMMEnable"), json!(false)),
            Action::set_value(&format!("{ap}/UAPSDEnable"), json!(true)),
            Action::set_value(&format!("{ap}/DirectMulticast"), json!(false)),
        ]
    );
}

#[test]
fn test_normalize_mac_upper_hyphen_becomes_lower_colon() {
    // Act
    let mac = normalize_mac("AA-BB-CC-00-00-01");

    // Assert
    assert_eq!(mac, Ok("aa:bb:cc:00:00:01".to_owned()));
}

#[test]
fn test_normalize_mac_trims_surrounding_spaces() {
    // Act
    let mac = normalize_mac("  AA:BB:CC:DD:EE:FF  ");

    // Assert
    assert_eq!(mac, Ok("aa:bb:cc:dd:ee:ff".to_owned()));
}

#[test]
fn test_normalize_mac_short_octet_count_is_usage() {
    // Act
    let mac = normalize_mac("AA:BB:CC:00:00");

    // Assert
    assert_eq!(
        mac,
        Err(CliError::Usage(
            "not a MAC address: AA:BB:CC:00:00".to_owned()
        ))
    );
}

#[test]
fn test_normalize_mac_non_hex_octet_is_usage() {
    // Act
    let mac = normalize_mac("AA:BB:CC:00:00:GG");

    // Assert
    assert_eq!(
        mac,
        Err(CliError::Usage(
            "not a MAC address: AA:BB:CC:00:00:GG".to_owned()
        ))
    );
}

#[test]
fn test_mac_filter_row_projects_mode_and_addresses() {
    // Arrange
    let ap = json!({
        "Alias": "PRIV1",
        "MACFiltering": {
            "Mode": "WHITELIST",
            "MACAddresses": ["aa:bb:cc:00:00:01"],
        },
    });

    // Act
    let row = mac_filter_row(&ap);

    // Assert
    assert_eq!(
        row,
        json!({"mode": "WHITELIST", "mac_addresses": ["aa:bb:cc:00:00:01"]})
    );
}

#[test]
fn test_mac_filter_row_missing_filtering_is_empty() {
    // Arrange
    let ap = json!({"Alias": "PRIV1"});

    // Act
    let row = mac_filter_row(&ap);

    // Assert
    assert_eq!(row, json!({"mode": null, "mac_addresses": []}));
}

#[test]
fn test_mac_filter_current_addresses_reads_only_strings() {
    // Arrange
    let ap = json!({
        "MACFiltering": {"MACAddresses": ["aa:bb:cc:00:00:01", 7]},
    });

    // Act
    let addresses = mac_filter_current_addresses(&ap);

    // Assert
    assert_eq!(addresses, vec!["aa:bb:cc:00:00:01".to_owned()]);
}

#[test]
fn test_mac_filter_options_default_is_empty() {
    // Arrange
    let options = MacFilterOptions::default();

    // Act
    let empty = options.is_empty();

    // Assert
    assert!(empty);
}

#[test]
fn test_mac_filter_options_mode_is_not_empty() {
    // Arrange
    let options = MacFilterOptions {
        mode: Some("disabled".to_owned()),
        ..MacFilterOptions::default()
    };

    // Act
    let empty = options.is_empty();

    // Assert
    assert!(!empty);
}

#[test]
fn test_mac_filter_options_add_is_not_empty() {
    // Arrange
    let options = MacFilterOptions {
        add: vec!["aa:bb:cc:00:00:01".to_owned()],
        ..MacFilterOptions::default()
    };

    // Act
    let empty = options.is_empty();

    // Assert
    assert!(!empty);
}

#[test]
fn test_mac_filter_options_remove_is_not_empty() {
    // Arrange
    let options = MacFilterOptions {
        remove: vec!["aa:bb:cc:00:00:01".to_owned()],
        ..MacFilterOptions::default()
    };

    // Act
    let empty = options.is_empty();

    // Assert
    assert!(!empty);
}

#[test]
fn test_mac_filter_options_clear_is_not_empty() {
    // Arrange
    let options = MacFilterOptions {
        clear: true,
        ..MacFilterOptions::default()
    };

    // Act
    let empty = options.is_empty();

    // Assert
    assert!(!empty);
}

#[test]
fn test_mac_filter_actions_mode_only_sets_the_mode() {
    // Arrange
    let options = MacFilterOptions {
        mode: Some("Blacklist".to_owned()),
        ..MacFilterOptions::default()
    };

    // Act
    let actions = mac_filter_actions("PRIV1", &[], &options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![Action::set_value(
            "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/MACFiltering/Mode",
            json!("BLACKLIST")
        )])
    );
}

#[test]
fn test_mac_filter_actions_add_normalises_and_dedupes() {
    // Arrange
    let current = vec!["aa:bb:cc:00:00:01".to_owned()];
    let options = MacFilterOptions {
        add: vec![
            "AA:BB:CC:00:00:01".to_owned(),
            "AA-BB-CC-00-00-02".to_owned(),
            "aa:bb:cc:00:00:02".to_owned(),
        ],
        ..MacFilterOptions::default()
    };

    // Act
    let actions = mac_filter_actions("PRIV1", &current, &options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![Action::set_value(
            "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/MACFiltering/MACAddresses",
            json!(["aa:bb:cc:00:00:01", "aa:bb:cc:00:00:02"])
        )])
    );
}

#[test]
fn test_mac_filter_actions_remove_drops_the_address() {
    // Arrange
    let current = vec![
        "aa:bb:cc:00:00:01".to_owned(),
        "aa:bb:cc:00:00:02".to_owned(),
    ];
    let options = MacFilterOptions {
        remove: vec!["AA-BB-CC-00-00-01".to_owned()],
        ..MacFilterOptions::default()
    };

    // Act
    let actions = mac_filter_actions("PRIV1", &current, &options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![Action::set_value(
            "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/MACFiltering/MACAddresses",
            json!(["aa:bb:cc:00:00:02"])
        )])
    );
}

#[test]
fn test_mac_filter_actions_clear_writes_an_empty_list() {
    // Arrange
    let current = vec!["aa:bb:cc:00:00:01".to_owned()];
    let options = MacFilterOptions {
        clear: true,
        ..MacFilterOptions::default()
    };

    // Act
    let actions = mac_filter_actions("PRIV1", &current, &options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![Action::set_value(
            "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/MACFiltering/MACAddresses",
            json!([])
        )])
    );
}

#[test]
fn test_mac_filter_actions_mode_and_list_keep_action_order() {
    // Arrange
    let current = vec!["aa:bb:cc:00:00:01".to_owned()];
    let options = MacFilterOptions {
        mode: Some("whitelist".to_owned()),
        add: vec!["AA-BB-CC-00-00-03".to_owned()],
        remove: vec!["aa:bb:cc:00:00:01".to_owned()],
        clear: false,
    };

    // Act
    let actions = mac_filter_actions("PRIV1", &current, &options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![
            Action::set_value(
                "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/MACFiltering/Mode",
                json!("WHITELIST")
            ),
            Action::set_value(
                "Device/WiFi/AccessPoints/AccessPoint[Alias=\"PRIV1\"]/MACFiltering/MACAddresses",
                json!(["aa:bb:cc:00:00:03"])
            ),
        ])
    );
}

#[test]
fn test_mac_filter_actions_empty_options_is_empty() {
    // Arrange
    let options = MacFilterOptions::default();

    // Act
    let actions = mac_filter_actions("PRIV1", &[], &options);

    // Assert
    assert_eq!(actions, Ok(Vec::new()));
}

#[test]
fn test_mac_filter_actions_invalid_mode_is_usage() {
    // Arrange
    let options = MacFilterOptions {
        mode: Some("yellow".to_owned()),
        ..MacFilterOptions::default()
    };

    // Act
    let actions = mac_filter_actions("PRIV1", &[], &options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage(
            "invalid MAC filter mode: yellow".to_owned()
        ))
    );
}

#[test]
fn test_mac_filter_actions_invalid_add_mac_is_usage() {
    // Arrange
    let options = MacFilterOptions {
        add: vec!["nope".to_owned()],
        ..MacFilterOptions::default()
    };

    // Act
    let actions = mac_filter_actions("PRIV1", &[], &options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("not a MAC address: nope".to_owned()))
    );
}

#[test]
fn test_mac_filter_actions_invalid_remove_mac_is_usage() {
    // Arrange
    let options = MacFilterOptions {
        remove: vec!["nope".to_owned()],
        ..MacFilterOptions::default()
    };

    // Act
    let actions = mac_filter_actions("PRIV1", &[], &options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("not a MAC address: nope".to_owned()))
    );
}

/// Build one radio wire object holding every advanced leaf.
fn radio_advanced_wire() -> Value {
    json!({
        "Alias": "RADIO2G4",
        "AutoChannelRefreshPeriod": 900,
        "ExtensionChannel": "AUTO",
        "GuardInterval": "AUTO",
        "BeaconPeriod": 100,
        "DTIMPeriod": 1,
        "FragmentationThreshold": 2346,
        "RTSThreshold": 2347,
        "RetryLimit": 7,
        "LongRetryLimit": 6,
        "PreambleType": "AUTO",
        "PacketAggregationEnable": true,
        "MCS": -1,
    })
}

#[test]
fn test_radio_advanced_row_projects_every_leaf() {
    // Arrange
    let radio = radio_advanced_wire();

    // Act
    let row = radio_advanced_row(&radio);

    // Assert
    assert_eq!(
        row,
        json!({
            "auto_channel_refresh_period": 900,
            "extension_channel": "AUTO",
            "guard_interval": "AUTO",
            "beacon_period": 100,
            "dtim_period": 1,
            "fragmentation_threshold": 2346,
            "rts_threshold": 2347,
            "retry_limit": 7,
            "long_retry_limit": 6,
            "preamble_type": "AUTO",
            "packet_aggregation_enable": true,
            "mcs": -1,
        })
    );
}

#[test]
fn test_radio_advanced_row_missing_leaves_are_null() {
    // Arrange
    let radio = json!({"Alias": "RADIO5G"});

    // Act
    let row = radio_advanced_row(&radio);

    // Assert
    assert_eq!(
        row,
        json!({
            "auto_channel_refresh_period": null,
            "extension_channel": null,
            "guard_interval": null,
            "beacon_period": null,
            "dtim_period": null,
            "fragmentation_threshold": null,
            "rts_threshold": null,
            "retry_limit": null,
            "long_retry_limit": null,
            "preamble_type": null,
            "packet_aggregation_enable": null,
            "mcs": null,
        })
    );
}

#[test]
fn test_radio_set_actions_builds_advanced_options_in_order() {
    // Arrange
    let options = WifiRadioSetOptions {
        auto_channel_refresh: Some("900".to_owned()),
        extension_channel: Some("above".to_owned()),
        guard_interval: Some("1xltf_0_8us".to_owned()),
        beacon_period: Some("100".to_owned()),
        dtim_period: Some("1".to_owned()),
        frag_threshold: Some("2346".to_owned()),
        rts_threshold: Some("2347".to_owned()),
        retry_limit: Some("7".to_owned()),
        long_retry_limit: Some("6".to_owned()),
        preamble: Some("short".to_owned()),
        packet_aggregation: Some(true),
        mcs: Some("-1".to_owned()),
        ..WifiRadioSetOptions::default()
    };

    // Act
    let actions = radio_set_actions("RADIO2G4", &options);

    // Assert
    let radio = "Device/WiFi/Radios/Radio[Alias=\"RADIO2G4\"]";
    assert_eq!(
        actions,
        Ok(vec![
            Action::set_value(&format!("{radio}/AutoChannelRefreshPeriod"), json!(900)),
            Action::set_value(
                &format!("{radio}/ExtensionChannel"),
                json!("ABOVECONTROLCHANNEL")
            ),
            Action::set_value(&format!("{radio}/GuardInterval"), json!("1XLTF_0_8US")),
            Action::set_value(&format!("{radio}/BeaconPeriod"), json!(100)),
            Action::set_value(&format!("{radio}/DTIMPeriod"), json!(1)),
            Action::set_value(&format!("{radio}/FragmentationThreshold"), json!(2346)),
            Action::set_value(&format!("{radio}/RTSThreshold"), json!(2347)),
            Action::set_value(&format!("{radio}/RetryLimit"), json!(7)),
            Action::set_value(&format!("{radio}/LongRetryLimit"), json!(6)),
            Action::set_value(&format!("{radio}/PreambleType"), json!("SHORT")),
            Action::set_value(&format!("{radio}/PacketAggregationEnable"), json!(true)),
            Action::set_value(&format!("{radio}/MCS"), json!(-1)),
        ])
    );
}

#[test]
fn test_extension_channel_value_accepts_each_case() {
    // Arrange
    let values = ["Auto", "ABOVE", "below"];

    // Act
    let mapped = values.map(extension_channel_value);

    // Assert
    assert_eq!(
        mapped,
        [
            Ok("AUTO"),
            Ok("ABOVECONTROLCHANNEL"),
            Ok("BELOWCONTROLCHANNEL"),
        ]
    );
}

#[test]
fn test_extension_channel_value_unknown_is_usage() {
    // Act
    let mapped = extension_channel_value("sideways");

    // Assert
    assert_eq!(
        mapped,
        Err(CliError::Usage(
            "invalid extension channel: sideways".to_owned()
        ))
    );
}

#[test]
fn test_guard_interval_value_accepts_each_wire_enum() {
    // Arrange
    let values = [
        "auto",
        "400nsec",
        "800NSEC",
        "1xltf_0_8us",
        "1XLTF_1_6US",
        "2XLTF_0_8US",
        "2XLTF_1_6US",
        "4XLTF_0_8US",
        "4XLTF_3_2US",
    ];

    // Act
    let mapped = values.map(guard_interval_value);

    // Assert
    assert_eq!(
        mapped,
        [
            Ok("AUTO"),
            Ok("400NSEC"),
            Ok("800NSEC"),
            Ok("1XLTF_0_8US"),
            Ok("1XLTF_1_6US"),
            Ok("2XLTF_0_8US"),
            Ok("2XLTF_1_6US"),
            Ok("4XLTF_0_8US"),
            Ok("4XLTF_3_2US"),
        ]
    );
}

#[test]
fn test_guard_interval_value_unknown_is_usage() {
    // Act
    let mapped = guard_interval_value("250nsec");

    // Assert
    assert_eq!(
        mapped,
        Err(CliError::Usage(
            "invalid guard interval: 250nsec".to_owned()
        ))
    );
}

#[test]
fn test_preamble_value_accepts_each_case() {
    // Arrange
    let values = ["short", "LONG", "Auto"];

    // Act
    let mapped = values.map(preamble_value);

    // Assert
    assert_eq!(mapped, [Ok("SHORT"), Ok("LONG"), Ok("AUTO")]);
}

#[test]
fn test_preamble_value_unknown_is_usage() {
    // Act
    let mapped = preamble_value("medium");

    // Assert
    assert_eq!(
        mapped,
        Err(CliError::Usage("invalid preamble type: medium".to_owned()))
    );
}

#[test]
fn test_parse_uint_accepts_surrounding_spaces() {
    // Act
    let value = parse_uint(" 4 ");

    // Assert
    assert_eq!(value, Ok(4));
}

#[test]
fn test_parse_uint_accepts_u32_max() {
    // Act
    let value = parse_uint("4294967295");

    // Assert
    assert_eq!(value, Ok(u32::MAX));
}

#[test]
fn test_parse_uint_rejects_negative_is_usage() {
    // Act
    let value = parse_uint("-1");

    // Assert
    assert_eq!(
        value,
        Err(CliError::Usage("not an unsigned integer: -1".to_owned()))
    );
}

#[test]
fn test_parse_uint_rejects_overflow_is_usage() {
    // Act
    let value = parse_uint("4294967296");

    // Assert
    assert_eq!(
        value,
        Err(CliError::Usage(
            "not an unsigned integer: 4294967296".to_owned()
        ))
    );
}

#[test]
fn test_parse_int_accepts_negative() {
    // Act
    let value = parse_int("-1");

    // Assert
    assert_eq!(value, Ok(-1));
}

#[test]
fn test_parse_int_rejects_overflow_is_usage() {
    // Act
    let value = parse_int("2147483648");

    // Assert
    assert_eq!(
        value,
        Err(CliError::Usage("not an integer: 2147483648".to_owned()))
    );
}

#[test]
fn test_host_leaf_action_builds_the_uid_xpath() {
    // Act
    let action = host_leaf_action(7, "Hidden", json!(true));

    // Assert
    assert_eq!(
        action,
        Action::set_value("Device/Hosts/Hosts/Host[@uid=\"7\"]/Hidden", json!(true))
    );
}

#[test]
fn test_raw_host_rows_keeps_control_fields() {
    // Arrange — the raw wire row already carries the host control leaves.
    let hosts = json!([{
        "uid": 1,
        "Active": true,
        "UnblockHoursCount": 4,
        "BlacklistStatus": true,
        "Hidden": true,
    }]);

    // Act
    let rows = raw_host_rows(&hosts, false);

    // Assert
    assert_eq!(
        rows,
        vec![json!({
            "uid": 1,
            "Active": true,
            "UnblockHoursCount": 4,
            "BlacklistStatus": true,
            "Hidden": true,
        })]
    );
}

#[test]
fn test_firewall_set_actions_projects_every_option() {
    // Arrange
    let options = FirewallSetOptions {
        port_scan_detection: Some(true),
        block_fragmented: Some(false),
    };

    // Act
    let actions = firewall_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        [
            Action::set_value("Device/Firewall/PortScanDetection", json!(true)),
            Action::set_value("Device/Firewall/BlockFragmentedIPPackets", json!(false)),
        ]
    );
}

#[test]
fn test_firewall_set_actions_empty_options_is_empty() {
    // Arrange
    let options = FirewallSetOptions::default();

    // Act
    let actions = firewall_set_actions(&options);

    // Assert
    assert_eq!(actions, []);
}

// -------------------------------------------- time and DNS controls (Phase 4B)

#[test]
fn test_time_set_actions_builds_every_option_in_order() {
    // Arrange — server pairs arrive out of order and the builder sorts them.
    let options = TimeSetOptions {
        enable: Some(false),
        servers: vec![
            "2".to_owned(),
            "ntp2.example".to_owned(),
            "1".to_owned(),
            "ntp1.example".to_owned(),
        ],
        timezone: Some("EST5EDT,M3.2.0,M11.1.0".to_owned()),
        sync_interval: Some("24".to_owned()),
    };

    // Act
    let actions = time_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![
            Action::set_value("Device/Time/Enable", json!(false)),
            Action::set_value("Device/Time/NTPServer1", json!("ntp1.example")),
            Action::set_value("Device/Time/NTPServer2", json!("ntp2.example")),
            Action::set_value("Device/Time/LocalTimeZone", json!("EST5EDT,M3.2.0,M11.1.0")),
            Action::set_value("Device/Time/NTPSyncInterval", json!(24)),
        ])
    );
}

#[test]
fn test_time_set_actions_empty_options_is_empty() {
    // Arrange
    let options = TimeSetOptions::default();

    // Act
    let actions = time_set_actions(&options);

    // Assert
    assert_eq!(actions, Ok(Vec::new()));
}

#[test]
fn test_time_set_actions_server_number_zero_is_usage() {
    // Arrange
    let options = TimeSetOptions {
        servers: vec!["0".to_owned(), "ntp.example".to_owned()],
        ..TimeSetOptions::default()
    };

    // Act
    let actions = time_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage(
            "NTP server number must be 1 to 5: 0".to_owned()
        ))
    );
}

#[test]
fn test_time_set_actions_server_number_six_is_usage() {
    // Arrange
    let options = TimeSetOptions {
        servers: vec!["6".to_owned(), "ntp.example".to_owned()],
        ..TimeSetOptions::default()
    };

    // Act
    let actions = time_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage(
            "NTP server number must be 1 to 5: 6".to_owned()
        ))
    );
}

#[test]
fn test_time_set_actions_server_number_not_integer_is_usage() {
    // Arrange
    let options = TimeSetOptions {
        servers: vec!["x".to_owned(), "ntp.example".to_owned()],
        ..TimeSetOptions::default()
    };

    // Act
    let actions = time_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("not an unsigned integer: x".to_owned()))
    );
}

#[test]
fn test_time_set_actions_odd_server_pair_is_usage() {
    // Arrange
    let options = TimeSetOptions {
        servers: vec!["1".to_owned()],
        ..TimeSetOptions::default()
    };

    // Act
    let actions = time_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("--server requires N HOST".to_owned()))
    );
}

#[test]
fn test_time_set_actions_empty_host_is_usage() {
    // Arrange
    let options = TimeSetOptions {
        servers: vec!["1".to_owned(), "  ".to_owned()],
        ..TimeSetOptions::default()
    };

    // Act
    let actions = time_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("NTP server 1 host is empty".to_owned()))
    );
}

#[test]
fn test_time_set_actions_duplicate_server_number_is_usage() {
    // Arrange
    let options = TimeSetOptions {
        servers: vec![
            "1".to_owned(),
            "a.example".to_owned(),
            "1".to_owned(),
            "b.example".to_owned(),
        ],
        ..TimeSetOptions::default()
    };

    // Act
    let actions = time_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("duplicate NTP server number: 1".to_owned()))
    );
}

#[test]
fn test_time_set_actions_invalid_sync_interval_is_usage() {
    // Arrange
    let options = TimeSetOptions {
        sync_interval: Some("-1".to_owned()),
        ..TimeSetOptions::default()
    };

    // Act
    let actions = time_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("not an unsigned integer: -1".to_owned()))
    );
}

#[test]
fn test_dns_set_actions_builds_global_and_forward_actions_in_order() {
    // Arrange
    let options = DnsSetOptions {
        relay_enable: Some(true),
        client_enable: Some(false),
        cache_size: Some("150".to_owned()),
        forward_uid: Some("1".to_owned()),
        forward_server: Some("9.9.9.9".to_owned()),
        forward_enable: Some(true),
        forward_remove: None,
    };

    // Act
    let actions = dns_set_actions(&options);

    // Assert
    let forward = "Device/DNS/Relay/Forwardings/Forwarding[@uid=\"1\"]";
    assert_eq!(
        actions,
        Ok(vec![
            Action::set_value("Device/DNS/Relay/Enable", json!(true)),
            Action::set_value("Device/DNS/Client/Enable", json!(false)),
            Action::set_value("Device/DNS/Relay/CacheSize", json!(150)),
            Action::set_value(&format!("{forward}/DNSServer"), json!("9.9.9.9")),
            Action::set_value(&format!("{forward}/Enable"), json!(true)),
        ])
    );
}

#[test]
fn test_dns_set_actions_forward_remove_builds_delete_child() {
    // Arrange
    let options = DnsSetOptions {
        forward_remove: Some("2".to_owned()),
        ..DnsSetOptions::default()
    };

    // Act
    let actions = dns_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![Action::delete_child(
            "Device/DNS/Relay/Forwardings/Forwarding[@uid=\"2\"]"
        )])
    );
}

#[test]
fn test_dns_set_actions_empty_options_is_empty() {
    // Arrange
    let options = DnsSetOptions::default();

    // Act
    let actions = dns_set_actions(&options);

    // Assert
    assert_eq!(actions, Ok(Vec::new()));
}

#[test]
fn test_dns_set_actions_forward_enable_only_builds_one_enable_action() {
    // Arrange
    let options = DnsSetOptions {
        forward_uid: Some("1".to_owned()),
        forward_enable: Some(false),
        ..DnsSetOptions::default()
    };

    // Act
    let actions = dns_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![Action::set_value(
            "Device/DNS/Relay/Forwardings/Forwarding[@uid=\"1\"]/Enable",
            json!(false)
        )])
    );
}

#[test]
fn test_dns_set_actions_forward_server_requires_uid() {
    // Arrange
    let options = DnsSetOptions {
        forward_server: Some("9.9.9.9".to_owned()),
        ..DnsSetOptions::default()
    };

    // Act
    let actions = dns_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage(
            "--forward-uid is required for forwarder changes".to_owned()
        ))
    );
}

#[test]
fn test_dns_set_actions_empty_forward_uid_is_usage() {
    // Arrange
    let options = DnsSetOptions {
        forward_uid: Some("  ".to_owned()),
        forward_enable: Some(false),
        ..DnsSetOptions::default()
    };

    // Act
    let actions = dns_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("forward uid is empty".to_owned()))
    );
}

#[test]
fn test_dns_set_actions_empty_forward_server_is_usage() {
    // Arrange
    let options = DnsSetOptions {
        forward_uid: Some("1".to_owned()),
        forward_server: Some(" ".to_owned()),
        ..DnsSetOptions::default()
    };

    // Act
    let actions = dns_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("forwarding server is empty".to_owned()))
    );
}

#[test]
fn test_dns_set_actions_forward_server_longer_than_45_is_usage() {
    // Arrange
    let options = DnsSetOptions {
        forward_uid: Some("1".to_owned()),
        forward_server: Some("a".repeat(46)),
        ..DnsSetOptions::default()
    };

    // Act
    let actions = dns_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage(
            "forwarding server is longer than 45 characters".to_owned()
        ))
    );
}

#[test]
fn test_dns_set_actions_forward_server_at_45_characters_is_accepted() {
    // Arrange
    let server = "a".repeat(45);
    let options = DnsSetOptions {
        forward_uid: Some("1".to_owned()),
        forward_server: Some(server.clone()),
        ..DnsSetOptions::default()
    };

    // Act
    let actions = dns_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Ok(vec![Action::set_value(
            "Device/DNS/Relay/Forwardings/Forwarding[@uid=\"1\"]/DNSServer",
            json!(server)
        )])
    );
}

#[test]
fn test_dns_set_actions_invalid_cache_size_is_usage() {
    // Arrange
    let options = DnsSetOptions {
        cache_size: Some("x".to_owned()),
        ..DnsSetOptions::default()
    };

    // Act
    let actions = dns_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("not an unsigned integer: x".to_owned()))
    );
}

#[test]
fn test_dns_set_actions_empty_forward_remove_uid_is_usage() {
    // Arrange
    let options = DnsSetOptions {
        forward_remove: Some("  ".to_owned()),
        ..DnsSetOptions::default()
    };

    // Act
    let actions = dns_set_actions(&options);

    // Assert
    assert_eq!(
        actions,
        Err(CliError::Usage("forward remove uid is empty".to_owned()))
    );
}

#[test]
fn test_write_gate_dns_set_delete_child_without_yes_is_a_confirmation_error() {
    // Arrange
    let actions = dns_set_actions(&DnsSetOptions {
        forward_remove: Some("1".to_owned()),
        ..DnsSetOptions::default()
    })
    .unwrap_or_default();
    let gate = WriteGate {
        dry_run: false,
        yes: false,
        what: "dns set".to_owned(),
        requires_confirmation: false,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(
        result,
        Err(CliError::Confirmation {
            message: "dns set is destructive; re-run with --yes (or --dry-run to preview)"
                .to_owned(),
            actions: Some(json!([{
                "method": "deleteChild",
                "xpath": "Device/DNS/Relay/Forwardings/Forwarding[@uid=\"1\"]",
            }])),
        })
    );
}

#[test]
fn test_write_gate_dns_set_delete_child_dry_run_previews_without_yes() {
    // Arrange
    let actions = dns_set_actions(&DnsSetOptions {
        forward_remove: Some("1".to_owned()),
        ..DnsSetOptions::default()
    })
    .unwrap_or_default();
    let gate = WriteGate {
        dry_run: true,
        yes: false,
        what: "dns set".to_owned(),
        requires_confirmation: false,
        guarded_methods: &GUARDED_METHODS,
        secrets: PreviewSecrets::Redact,
        kind: WriteKind::Other,
    };

    // Act
    let result = write_gate(&actions, &gate);

    // Assert
    assert_eq!(
        result,
        Ok(Some(json!({
            "dry_run": true,
            "actions": [{
                "method": "deleteChild",
                "xpath": "Device/DNS/Relay/Forwardings/Forwarding[@uid=\"1\"]",
            }],
        })))
    );
}

#[test]
fn test_leaf_row_omits_every_global_option_including_color() {
    // Arrange
    let get = leaf_row("get");

    // Act
    let opts = get.get("opts").cloned().unwrap_or(Value::Null);

    // Assert
    assert_eq!(opts, json!([]));
}

#[test]
fn test_leaf_rows_include_time_and_dns_read_and_set() {
    // Arrange
    let paths = leaf_paths();

    // Act
    let has_time = paths.contains(&"time".to_owned());
    let has_time_set = paths.contains(&"time set".to_owned());
    let has_dns = paths.contains(&"dns".to_owned());
    let has_dns_set = paths.contains(&"dns set".to_owned());

    // Assert
    assert!(has_time);
    assert!(has_time_set);
    assert!(has_dns);
    assert!(has_dns_set);
}

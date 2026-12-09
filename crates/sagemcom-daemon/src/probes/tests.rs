// SPDX-License-Identifier: MIT

//! Unit tests for the pure link predicate and the probe helpers.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use if_addrs::{IfAddr, IfOperStatus, Ifv4Addr, Ifv6Addr, Interface};
use tokio::task::JoinSet;

use super::{
    InterfaceFlags, InterfaceRecord, LinkStatus, ProbeError, Probes, RealProbes, drain_sites,
    group, link_up, local_link, response_ok, select_link,
};
use crate::config::AUTO_INTERFACE;

/// Set the flags of an up, non-loopback interface.
const UP: InterfaceFlags = InterfaceFlags::UP;

/// Set the flags of an up loopback interface.
const LOOPBACK_UP: InterfaceFlags = InterfaceFlags::UP.union(InterfaceFlags::LOOPBACK);

/// Build one interface record for the link table.
fn record(name: &str, flags: InterfaceFlags, addresses: &[&str]) -> InterfaceRecord {
    let mut v4 = Vec::new();
    let mut v6 = Vec::new();
    for address in addresses {
        if address.contains(':') {
            v6.push(
                address
                    .parse::<Ipv6Addr>()
                    .expect("parse the test IPv6 address"),
            );
        } else {
            v4.push(
                address
                    .parse::<Ipv4Addr>()
                    .expect("parse the test IPv4 address"),
            );
        }
    }
    InterfaceRecord {
        name: name.to_owned(),
        flags,
        v4,
        v6,
    }
}

/// Build one `if_addrs` entry, as the operating system would report it.
fn interface(name: &str, address: &str, up: bool) -> Interface {
    let addr = if address.contains(':') {
        IfAddr::V6(Ifv6Addr {
            ip: address
                .parse::<Ipv6Addr>()
                .expect("parse the test IPv6 address"),
            netmask: Ipv6Addr::UNSPECIFIED,
            prefixlen: 64,
            broadcast: None,
        })
    } else {
        IfAddr::V4(Ifv4Addr {
            ip: address
                .parse::<Ipv4Addr>()
                .expect("parse the test IPv4 address"),
            netmask: Ipv4Addr::new(255, 255, 255, 0),
            prefixlen: 24,
            broadcast: None,
        })
    };
    Interface {
        name: name.to_owned(),
        addr,
        index: None,
        oper_status: if up {
            IfOperStatus::Up
        } else {
            IfOperStatus::Down
        },
        is_p2p: false,
        mac_addr: None,
    }
}

#[test]
fn test_link_up_empty_records_returns_false() {
    // Arrange
    let records: Vec<InterfaceRecord> = Vec::new();

    // Act
    let up = link_up(&records);

    // Assert
    assert!(!up);
}

#[test]
fn test_link_up_loopback_returns_false() {
    // Arrange
    let records = [record("lo0", LOOPBACK_UP, &["127.0.0.1"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(!up);
}

#[test]
fn test_link_up_link_local_v4_returns_false() {
    // Arrange
    let records = [record("en0", UP, &["169.254.10.20"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(!up);
}

#[test]
fn test_link_up_link_local_v4_upper_bound_returns_false() {
    // Arrange
    let records = [record("en0", UP, &["169.254.255.255"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(!up);
}

#[test]
fn test_link_up_v4_just_above_link_local_returns_true() {
    // Arrange
    let records = [record("en0", UP, &["169.255.0.1"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(up);
}

#[test]
fn test_link_up_link_local_v6_returns_false() {
    // Arrange
    let records = [record("en0", UP, &["fe80::1"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(!up);
}

#[test]
fn test_link_up_link_local_v6_upper_bound_returns_false() {
    // Arrange
    let records = [record("en0", UP, &["febf:ffff::1"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(!up);
}

#[test]
fn test_link_up_v6_just_above_link_local_returns_true() {
    // Arrange
    let records = [record("en0", UP, &["fec0::1"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(up);
}

#[test]
fn test_link_up_down_interface_returns_false() {
    // Arrange
    let records = [record("en0", InterfaceFlags::default(), &["192.168.1.10"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(!up);
}

#[test]
fn test_link_up_no_addresses_returns_false() {
    // Arrange
    let records = [record("en0", UP, &[])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(!up);
}

#[test]
fn test_link_up_valid_v4_returns_true() {
    // Arrange
    let records = [record("en0", UP, &["192.168.1.10"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(up);
}

#[test]
fn test_link_up_valid_v6_returns_true() {
    // Arrange
    let records = [record("en0", UP, &["2001:db8::1"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(up);
}

#[test]
fn test_link_up_link_local_v4_with_valid_v6_returns_true() {
    // Arrange
    let records = [record("en0", UP, &["169.254.10.20", "2001:db8::1"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(up);
}

#[test]
fn test_link_up_valid_v4_with_link_local_v6_returns_true() {
    // Arrange
    let records = [record("en0", UP, &["192.168.1.10", "fe80::1"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(up);
}

#[test]
fn test_link_up_both_link_local_returns_false() {
    // Arrange
    let records = [record("en0", UP, &["169.254.10.20", "fe80::1"])];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(!up);
}

#[test]
fn test_link_up_one_usable_record_returns_true() {
    // Arrange
    let records = [
        record("lo0", LOOPBACK_UP, &["127.0.0.1"]),
        record("en0", UP, &["192.168.1.10"]),
    ];

    // Act
    let up = link_up(&records);

    // Assert
    assert!(up);
}

#[test]
fn test_local_link_auto_picks_first_usable_returns_up() {
    // Arrange
    let records = [
        record("a0", InterfaceFlags::default(), &["192.168.1.10"]),
        record("z0", UP, &["192.168.1.20"]),
    ];

    // Act
    let status = select_link(&records, AUTO_INTERFACE);

    // Assert
    assert_eq!(status, LinkStatus::Up);
}

#[test]
fn test_local_link_auto_no_usable_record_returns_down() {
    // Arrange
    let records = [
        record("lo0", LOOPBACK_UP, &["127.0.0.1"]),
        record("en0", UP, &["169.254.10.20"]),
    ];

    // Act
    let status = select_link(&records, AUTO_INTERFACE);

    // Assert
    assert_eq!(status, LinkStatus::Down);
}

#[test]
fn test_local_link_explicit_present_up_returns_up() {
    // Arrange
    let records = [record("en0", UP, &["192.168.1.10"])];

    // Act
    let status = select_link(&records, "en0");

    // Assert
    assert_eq!(status, LinkStatus::Up);
}

#[test]
fn test_local_link_explicit_loopback_returns_down() {
    // Arrange — an explicit loopback interface must not satisfy the link gate.
    let records = [record("lo0", LOOPBACK_UP, &["127.0.0.1"])];

    // Act
    let status = select_link(&records, "lo0");

    // Assert
    assert_eq!(status, LinkStatus::Down);
}

#[test]
fn test_local_link_explicit_link_local_only_returns_down() {
    // Arrange — an up interface with only a link-local address cannot route.
    let records = [record("en0", UP, &["169.254.10.20", "fe80::1"])];

    // Act
    let status = select_link(&records, "en0");

    // Assert
    assert_eq!(status, LinkStatus::Down);
}

#[test]
fn test_local_link_explicit_present_down_returns_down() {
    // Arrange
    let records = [record("en0", InterfaceFlags::default(), &["192.168.1.10"])];

    // Act
    let status = select_link(&records, "en0");

    // Assert
    assert_eq!(status, LinkStatus::Down);
}

#[test]
fn test_local_link_explicit_missing_returns_down() {
    // Arrange
    let records = [record("en0", UP, &["192.168.1.10"])];

    // Act
    let status = select_link(&records, "wlan0");

    // Assert
    assert_eq!(status, LinkStatus::Down);
}

#[test]
fn test_local_link_adapter_with_unknown_interface_returns_down() {
    // Act — the real if-addrs adapter cannot find this interface on any host.
    let status = local_link("definitely-not-an-interface0").expect("the host lists its interfaces");

    // Assert
    assert_eq!(status, LinkStatus::Down);
}

#[test]
fn test_interfaces_grouped_by_name_merge_addresses() {
    // Arrange
    let interfaces = [
        interface("en0", "192.168.1.10", true),
        interface("en0", "2001:db8::1", true),
        interface("lo0", "127.0.0.1", true),
        interface("utun1", "10.0.0.2", false),
    ];
    let expected = [
        record("en0", UP, &["192.168.1.10", "2001:db8::1"]),
        record("lo0", LOOPBACK_UP, &["127.0.0.1"]),
        record("utun1", InterfaceFlags::default(), &["10.0.0.2"]),
    ];

    // Act
    let records = group(&interfaces);

    // Assert
    assert_eq!(records, expected);
}

#[test]
fn test_response_ok_status_200_returns_true() {
    // Act
    let ok = response_ok(200);

    // Assert
    assert!(ok);
}

#[test]
fn test_response_ok_status_399_returns_true() {
    // Act
    let ok = response_ok(399);

    // Assert
    assert!(ok);
}

#[test]
fn test_response_ok_status_400_returns_false() {
    // Act
    let ok = response_ok(400);

    // Assert
    assert!(!ok);
}

#[test]
fn test_response_ok_status_500_returns_false() {
    // Act
    let ok = response_ok(500);

    // Assert
    assert!(!ok);
}

#[tokio::test]
async fn test_sites_ok_empty_sites_returns_false() {
    // Arrange
    let sites: Vec<String> = Vec::new();

    // Act
    let ok = super::sites_ok(&sites, Duration::from_millis(10))
        .await
        .expect("the empty list builds no client");

    // Assert
    assert!(!ok);
}

#[tokio::test]
async fn test_drain_sites_all_tasks_aborted_returns_task_error() {
    // Arrange — every task is aborted before it returns a site result.
    let mut probes = JoinSet::new();
    probes.spawn(std::future::pending::<bool>());
    probes.abort_all();

    // Act
    let outcome = drain_sites(probes).await;

    // Assert — a task death is a probe failure, not "all sites failed".
    assert!(matches!(outcome, Err(ProbeError::Task { .. })));
}

#[test]
fn test_real_probes_link_unknown_interface_returns_down() {
    // Arrange — the real adapter cannot find this interface on any host.
    let probes = RealProbes;

    // Act
    let status = probes
        .link("definitely-not-an-interface0")
        .expect("the host lists its interfaces");

    // Assert
    assert_eq!(status, LinkStatus::Down);
}

#[tokio::test]
async fn test_real_probes_modem_loopback_listener_returns_true() {
    // Arrange — a loopback listener stands in for the modem port.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind a loopback listener");
    let port = listener
        .local_addr()
        .expect("read the loopback address")
        .port();
    let probes = RealProbes;

    // Act
    let reachable = probes
        .modem("127.0.0.1", port, Duration::from_secs(1))
        .await;

    // Assert
    assert!(reachable);
}

#[tokio::test]
async fn test_real_probes_sites_empty_list_returns_false() {
    // Arrange
    let probes = RealProbes;
    let sites: Vec<String> = Vec::new();

    // Act
    let ok = probes
        .sites(&sites, Duration::from_millis(10))
        .await
        .expect("the empty list builds no client");

    // Assert
    assert!(!ok);
}

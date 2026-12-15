// SPDX-License-Identifier: MIT

//! Render the DNS, DHCP, NAT, firewall and diagnostic human views.

use serde_json::Value;

use super::super::{HumanRender, HumanView};
use super::{Column, View};

/// Select the columns of the DNS server table.
const DNS_SERVER_COLUMNS: [Column; 5] = [
    Column::text("Alias", "alias"),
    Column::flag("Enable", "enable"),
    Column::state("Status", "status"),
    Column::text("DNSServer", "server"),
    Column::text("Type", "type"),
];

/// Select the columns of the DNS forwarding table.
const DNS_FORWARDING_COLUMNS: [Column; 3] = [
    Column::text("uid", "uid"),
    Column::text("server", "server"),
    Column::flag("enable", "enable"),
];

/// Select the columns of the DHCP lease table.
const DHCP_LEASE_COLUMNS: [Column; 5] = [
    Column::text("name", "name"),
    Column::text("ip", "ip"),
    Column::text("mac", "mac"),
    Column::duration("lease_s", "lease"),
    Column::flag("active", "active"),
];

/// Select the columns of the DHCP reservation table.
const DHCP_RESERVATION_COLUMNS: [Column; 4] = [
    Column::text("alias", "alias"),
    Column::text("mac", "mac"),
    Column::text("ip", "ip"),
    Column::flag("enabled", "enabled"),
];

/// Select the columns of the port-forwarding table.
const PORTFW_COLUMNS: [Column; 10] = [
    Column::text("uid", "uid"),
    Column::text("alias", "alias"),
    Column::flag("enabled", "enabled"),
    Column::state("status", "status"),
    Column::text("proto", "proto"),
    Column::text("ext_port", "ext_port"),
    Column::text("int_port", "int_port"),
    Column::text("ip", "ip"),
    Column::text("remote", "remote"),
    Column::text("desc", "desc"),
];

/// Select the columns of the firewall interface table.
const FIREWALL_INTERFACE_COLUMNS: [Column; 5] = [
    Column::text("uid", "uid"),
    Column::text("iface", "iface"),
    Column::flag("RespondToPing4", "respond_ping4"),
    Column::flag("RespondToPing6", "respond_ping6"),
    Column::flag("EnableIpSourceCheck", "ip_source_check"),
];

/// Select the columns of the dynamic DNS client table.
const DDNS_CLIENT_COLUMNS: [Column; 6] = [
    Column::text("uid", "uid"),
    Column::flag("Enable", "enable"),
    Column::text("Username", "username"),
    Column::text("Password", "password"),
    Column::state("LastUpdateStatus", "last_update_status"),
    Column::text("hostnames", "hostnames"),
];

/// Select the columns of the `UPnP` mapping table.
const UPNP_MAPPING_COLUMNS: [Column; 7] = [
    Column::text("uid", "uid"),
    Column::text("alias", "alias"),
    Column::text("ext_port", "ext_port"),
    Column::text("int_port", "int_port"),
    Column::text("ip", "ip"),
    Column::flag("enabled", "enabled"),
    Column::text("proto", "proto"),
];

/// Select the columns of the ARP table.
const ARP_COLUMNS: [Column; 5] = [
    Column::text("Alias", "alias"),
    Column::text("IPAddress", "ip"),
    Column::text("PhysAddress", "mac"),
    Column::state("Status", "status"),
    Column::text("Interface", "interface"),
];

/// Dispatch one network-family view.
pub(super) fn render(view: HumanView, value: &Value, options: &HumanRender) -> Option<Vec<String>> {
    let lines = match view {
        HumanView::Dns => dns(value, options),
        HumanView::DhcpLeases => View::new(options).table(&DHCP_LEASE_COLUMNS, value),
        HumanView::DhcpReservations => View::new(options).table(&DHCP_RESERVATION_COLUMNS, value),
        HumanView::Portfw => View::new(options).table(&PORTFW_COLUMNS, value),
        HumanView::Dmz => dmz(value, options),
        HumanView::Firewall => firewall(value, options),
        HumanView::Ddns => ddns(value, options),
        HumanView::Upnp => upnp(value, options),
        HumanView::DiagArp => View::new(options).table(&ARP_COLUMNS, value),
        HumanView::DiagSpeedtestResults => View::new(options).styled_object(value),
        _ => return None,
    };
    Some(lines)
}

/// Render the DNS view.
fn dns(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let null = Value::Null;
    let mut lines = vec![
        format!(
            "{}: {}",
            view.key("hostnames"),
            view.field_token(value, "hostnames")
        ),
        format!(
            "{}: {}",
            view.key("local_domains"),
            view.field_token(value, "local_domains")
        ),
    ];
    let servers = value.get("servers").unwrap_or(&null);
    lines.extend(view.section("servers:", view.table(&DNS_SERVER_COLUMNS, servers)));
    let relay = value.get("relay").unwrap_or(&null);
    lines.extend(view.section("relay:", view.styled_object(relay)));
    let forwardings = value.get("forwardings").unwrap_or(&null);
    lines.extend(view.section(
        "forwardings:",
        view.table(&DNS_FORWARDING_COLUMNS, forwardings),
    ));
    lines
}

/// Render the DMZ view.
fn dmz(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let rows = [
        ("enabled", view.field_bool(value, "enabled")),
        ("status", view.field_state(value, "status")),
        ("ip", view.field_token(value, "ip")),
        ("mac", view.field_token(value, "mac")),
    ];
    view.kv(&rows, 0)
}

/// Render the firewall view.
fn firewall(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let rows = [
        ("enable", view.field_bool(value, "Enable")),
        ("config", view.field_token(value, "Config")),
        ("advanced level", view.field_token(value, "AdvancedLevel")),
        ("type", view.field_token(value, "Type")),
        (
            "port scan detection",
            view.field_bool(value, "PortScanDetection"),
        ),
        (
            "block fragmented",
            view.field_bool(value, "BlockFragmentedIPPackets"),
        ),
        ("levels", view.field_list(value, "levels")),
    ];
    let mut lines = view.kv(&rows, 0);
    let null = Value::Null;
    let interfaces = value.get("interfaces").unwrap_or(&null);
    lines.extend(view.section(
        "interfaces:",
        view.table(&FIREWALL_INTERFACE_COLUMNS, interfaces),
    ));
    lines
}

/// Render the dynamic DNS view.
fn ddns(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let null = Value::Null;
    let mut lines = vec![format!(
        "{}: {}",
        view.key("services"),
        view.field_list(value, "services")
    )];
    let clients = value.get("clients").unwrap_or(&null);
    lines.extend(view.section("clients:", view.table(&DDNS_CLIENT_COLUMNS, clients)));
    lines
}

/// Render the `UPnP` view.
fn upnp(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let rows = [
        ("enabled", view.field_bool(value, "enabled")),
        ("igd", view.field_bool(value, "igd")),
    ];
    let null = Value::Null;
    let mut lines = view.kv(&rows, 0);
    let mappings = value.get("mappings").unwrap_or(&null);
    lines.extend(view.section("mappings:", view.table(&UPNP_MAPPING_COLUMNS, mappings)));
    lines
}

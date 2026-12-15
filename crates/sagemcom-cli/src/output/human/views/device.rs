// SPDX-License-Identifier: MIT

//! Render the device, network-interface and Wi-Fi human views.

use serde_json::{Value, json};

use super::super::{HumanRender, HumanView};
use super::{Column, View, byte_count, field, human_bytes, human_duration};

/// Select the Wi-Fi columns of `status`.
const STATUS_WIFI_COLUMNS: [Column; 4] = [
    Column::text("alias", "alias"),
    Column::text("ssid", "ssid"),
    Column::flag("on", "on"),
    Column::state("status", "status"),
];

/// Select the columns of the hosts table.
const HOST_COLUMNS: [Column; 8] = [
    Column::text("uid", "uid"),
    Column::text("name", "name"),
    Column::text("ip", "ip"),
    Column::text("mac", "mac"),
    Column::flag("active", "active"),
    Column::text("link", "link"),
    Column::text("type", "type"),
    Column::duration("lease_s", "lease"),
];

/// Select the columns of the WAN IPv4 table.
const WAN_IPV4_COLUMNS: [Column; 6] = [
    Column::text("IPAddress", "ip"),
    Column::text("SubnetMask", "subnet"),
    Column::text("IPGateway", "gateway"),
    Column::text("Dns", "dns"),
    Column::text("AddressingType", "addressing"),
    Column::state("Status", "status"),
];

/// Select the columns of the WAN IPv6 table.
const WAN_IPV6_COLUMNS: [Column; 3] = [
    Column::text("IPAddress", "ip"),
    Column::text("Origin", "origin"),
    Column::state("IPAddressStatus", "status"),
];

/// Select the columns of the WAN IPv6-prefix table.
const WAN_PREFIX_COLUMNS: [Column; 3] = [
    Column::text("Prefix", "prefix"),
    Column::text("Origin", "origin"),
    Column::state("PrefixStatus", "status"),
];

/// Select the columns of the LAN IPv4 table.
const LAN_IPV4_COLUMNS: [Column; 3] = [
    Column::text("IPAddress", "ip"),
    Column::text("SubnetMask", "subnet"),
    Column::text("AddressingType", "addressing"),
];

/// Select the columns of the fiber image table.
const FIBER_IMAGE_COLUMNS: [Column; 3] = [
    Column::text("version", "version"),
    Column::flag("active", "active"),
    Column::flag("committed", "committed"),
];

/// Select the columns of the process table.
const PROCESS_COLUMNS: [Column; 5] = [
    Column::text("PID", "PID"),
    Column::text("Command", "Command"),
    Column::text("Size", "Size"),
    Column::text("CPUTime", "CPUTime"),
    Column::text("State", "State"),
];

/// Select the columns of the voice-line table.
const VOICE_LINE_COLUMNS: [Column; 5] = [
    Column::text("uid", "uid"),
    Column::flag("Enable", "enable"),
    Column::state("Status", "status"),
    Column::text("DirectoryNumber", "number"),
    Column::text("CallState", "call_state"),
];

/// Select the columns of the voice-port table.
const VOICE_PORT_COLUMNS: [Column; 4] = [
    Column::text("Alias", "alias"),
    Column::text("PhyInterfaceType", "type"),
    Column::state("Status", "status"),
    Column::text("Description", "description"),
];

/// Select the columns of the USB interface table.
const USB_INTERFACE_COLUMNS: [Column; 2] = [
    Column::text("Alias", "alias"),
    Column::state("Status", "status"),
];

/// Select the columns of the USB device table.
const USB_DEVICE_COLUMNS: [Column; 3] = [
    Column::text("interface", "interface"),
    Column::text("vid", "vid"),
    Column::text("pid", "pid"),
];

/// Select the columns of the Wi-Fi network table.
const WIFI_COLUMNS: [Column; 10] = [
    Column::text("alias", "alias"),
    Column::text("ssid", "ssid"),
    Column::text("ap", "ap"),
    Column::text("band", "band"),
    Column::text("channel", "channel"),
    Column::flag("enabled", "enabled"),
    Column::state("status", "status"),
    Column::text("clients", "clients"),
    Column::text("security", "security"),
    Column::text("password", "password"),
];

/// Select the columns of the radio table.
const RADIO_COLUMNS: [Column; 10] = [
    Column::text("Alias", "alias"),
    Column::flag("Enable", "enable"),
    Column::state("Status", "status"),
    Column::text("OperatingFrequencyBand", "band"),
    Column::text("OperatingStandards", "standards"),
    Column::text("Channel", "channel"),
    Column::flag("AutoChannelEnable", "auto_channel"),
    Column::text("OperatingChannelBandwidth", "bandwidth"),
    Column::text("TransmitPower", "tx_power"),
    Column::text("MaxBitRate", "max_bitrate"),
];

/// Select the columns of the wireless-client table.
const WIFI_CLIENT_COLUMNS: [Column; 10] = [
    Column::text("name", "name"),
    Column::text("mac", "mac"),
    Column::text("ip", "ip"),
    Column::text("ap", "ap"),
    Column::text("ssid", "ssid"),
    Column::text("signal_dbm", "signal"),
    Column::text("down_kbps", "down"),
    Column::text("up_kbps", "up"),
    Column::text("std", "std"),
    Column::flag("active", "active"),
];

/// Dispatch one device-family view.
pub(super) fn render(view: HumanView, value: &Value, options: &HumanRender) -> Option<Vec<String>> {
    let lines = match view {
        HumanView::Status => status(value, options),
        HumanView::Info => info(value, options),
        HumanView::Hosts => View::new(options).table(&HOST_COLUMNS, value),
        HumanView::HostShow
        | HumanView::Time
        | HumanView::WifiSteering
        | HumanView::WifiRadioAdvanced => View::new(options).styled_object(value),
        HumanView::Wan => wan(value, options),
        HumanView::Fiber => fiber(value, options),
        HumanView::Lan => lan(value, options),
        HumanView::Voice => voice(value, options),
        HumanView::Usb => usb(value, options),
        HumanView::Leds => leds(value, options),
        HumanView::WifiList | HumanView::WifiShow => View::new(options).table(&WIFI_COLUMNS, value),
        HumanView::WifiRadios => View::new(options).table(&RADIO_COLUMNS, value),
        HumanView::WifiClients => View::new(options).table(&WIFI_CLIENT_COLUMNS, value),
        HumanView::WifiMacFilter => wifi_mac_filter(value, options),
        _ => return None,
    };
    Some(lines)
}

/// Render the status summary.
fn status(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let mut lines = Vec::new();
    lines.push(status_identity(view, value));
    lines.push(format!(
        "{}: {}",
        view.key("uptime"),
        view.field_duration(value, "uptime_s")
    ));
    lines.push(status_metrics(view, value));
    lines.extend(status_wan(view, value));
    lines.extend(status_fiber(view, value));
    let null = Value::Null;
    let wifi = value.get("wifi").unwrap_or(&null);
    lines.extend(view.section("wifi:", view.table(&STATUS_WIFI_COLUMNS, wifi)));
    lines.push(format!(
        "{}: {} active, {} known",
        view.key("hosts"),
        field_count(view, value, "hosts_active"),
        field_count(view, value, "hosts_known")
    ));
    lines
}

/// Render the first status line.
fn status_identity(view: View<'_>, value: &Value) -> String {
    let model = match value.get("model") {
        Some(Value::String(text)) => view.heading(text),
        Some(other) => view.token(other),
        None => view.unknown(),
    };
    format!(
        "{model}  {} {}  {} {}",
        view.key("firmware"),
        view.field_token(value, "fw"),
        view.key("serial"),
        view.field_token(value, "serial")
    )
}

/// Render the CPU, memory and temperature status line.
fn status_metrics(view: View<'_>, value: &Value) -> String {
    let cpu = percent_field(view, value, "cpu_pct");
    let memory = percent_field(view, value, "mem_used_pct");
    let temp = temp_field(view, value, "temp_c");
    format!(
        "{}: {cpu}  {}: {memory}  {}: {temp}",
        view.key("cpu"),
        view.key("memory"),
        view.key("temp")
    )
}

/// Render one percentage field.
fn percent_field(view: View<'_>, value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::Number(number)) => view.number(&percent_text(number)),
        None | Some(Value::Null) => view.unknown(),
        Some(other) => view.token(other),
    }
}

/// Render one number with the percent suffix.
fn percent_text(number: &serde_json::Number) -> String {
    let text = number.to_string();
    let trimmed = text.strip_suffix(".0").unwrap_or(&text);
    format!("{trimmed}%")
}

/// Render one temperature field.
fn temp_field(view: View<'_>, value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::Number(number)) => view.number(&format!("{number} C")),
        None | Some(Value::Null) => view.unknown(),
        Some(other) => view.token(other),
    }
}

/// Render the status WAN block.
fn status_wan(view: View<'_>, value: &Value) -> Vec<String> {
    let null = Value::Null;
    let wan = value.get("wan").unwrap_or(&null);
    let rows = [
        ("status", view.field_state(wan, "status")),
        ("ipv4", view.field_token(wan, "ipv4")),
        ("gateway", view.field_token(wan, "gw")),
        ("dns", view.field_token(wan, "dns")),
        ("ipv6", view.field_list(wan, "ipv6_prefix")),
    ];
    view.section("wan:", view.kv(&rows, 0))
}

/// Render the status fiber block.
fn status_fiber(view: View<'_>, value: &Value) -> Vec<String> {
    let null = Value::Null;
    let fiber = value.get("fiber").unwrap_or(&null);
    let rows = [
        ("status", view.field_state(fiber, "status")),
        ("rx", dbm_field(view, fiber, "rx_dbm")),
        ("tx", dbm_field(view, fiber, "tx_dbm")),
        ("alarm", view.field_state(fiber, "alarm")),
    ];
    view.section("fiber:", view.kv(&rows, 0))
}

/// Render one dBm number field.
fn dbm_field(view: View<'_>, value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::Number(number)) => view.number(&format!("{number} dBm")),
        None | Some(Value::Null) => view.unknown(),
        Some(other) => view.token(other),
    }
}

/// Render one numeric field as a colored number.
fn field_count(view: View<'_>, value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::Number(number)) => view.number(&number.to_string()),
        None | Some(Value::Null) => view.unknown(),
        Some(other) => view.token(other),
    }
}

/// Render the info command.
fn info(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let mut lines = Vec::new();
    lines.extend(view.section("device:", view.kv(&info_device_rows(view, value), 0)));
    lines.extend(view.section("memory:", view.kv(&memory_rows(view, value), 0)));
    lines.push(format!(
        "{}: {}",
        view.key("cpu"),
        percent_field(view, value, "CPUUsage")
    ));
    lines.push(format!(
        "{}: {}",
        view.key("temperatures"),
        view.field_list(value, "Temperatures")
    ));
    if let Some(processes) = value.get("Processes") {
        lines.extend(view.section("processes:", view.table(&PROCESS_COLUMNS, processes)));
    }
    lines
}

/// Return the device key/value rows of `info`.
fn info_device_rows<'a>(view: View<'_>, value: &'a Value) -> Vec<(&'a str, String)> {
    let Some(object) = value.as_object() else {
        return Vec::new();
    };
    object
        .iter()
        .filter(|(key, item)| {
            !item.is_object()
                && !item.is_array()
                && !matches!(
                    key.as_str(),
                    "MemoryStatus" | "CPUUsage" | "Temperatures" | "Processes"
                )
        })
        .map(|(key, item)| {
            let rendered = if key == "UpTime" {
                match item.as_i64() {
                    Some(seconds) => view.string(&human_duration(seconds)),
                    None => view.token(item),
                }
            } else {
                view.token(item)
            };
            (key.as_str(), rendered)
        })
        .collect()
}

/// Return the memory key/value rows of `info`.
fn memory_rows(view: View<'_>, value: &Value) -> Vec<(&'static str, String)> {
    let memory = value.get("MemoryStatus").and_then(Value::as_object);
    let total = memory.and_then(|object| object.get("Total"));
    let available = memory.and_then(|object| object.get("Available"));
    vec![
        ("total", token_or_unknown(view, total)),
        ("available", token_or_unknown(view, available)),
        ("used", used_memory_text(view, total, available)),
    ]
}

/// Render one optional value as a token or the unknown placeholder.
fn token_or_unknown(view: View<'_>, value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => view.unknown(),
        Some(other) => view.token(other),
    }
}

/// Render the used-memory percentage from total and available counts.
fn used_memory_text(view: View<'_>, total: Option<&Value>, available: Option<&Value>) -> String {
    let total = total.and_then(Value::as_f64);
    let available = available.and_then(Value::as_f64);
    let (Some(total), Some(available)) = (total, available) else {
        return view.unknown();
    };
    if total == 0.0 {
        return view.unknown();
    }
    let percent = 100.0 * (1.0 - available / total);
    let text = format!("{percent:.1}");
    let trimmed = text.strip_suffix(".0").unwrap_or(&text);
    view.number(&format!("{trimmed}%"))
}

/// Render the WAN command.
fn wan(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let null = Value::Null;
    let mut lines = vec![
        format!(
            "{}: {}",
            view.key("status"),
            view.field_state(value, "status")
        ),
        format!(
            "{}: {}",
            view.key("interface"),
            view.field_token(value, "ifname")
        ),
        format!(
            "{}: {}",
            view.key("link up"),
            view.field_duration(value, "link_up_s")
        ),
    ];
    let ipv4 = value.get("ipv4").unwrap_or(&null);
    lines.extend(view.section("ipv4:", view.table(&WAN_IPV4_COLUMNS, ipv4)));
    let ipv6 = value.get("ipv6").unwrap_or(&null);
    lines.extend(view.section("ipv6:", view.table(&WAN_IPV6_COLUMNS, ipv6)));
    let prefixes = value.get("ipv6_prefixes").unwrap_or(&null);
    lines.extend(view.section("ipv6 prefixes:", view.table(&WAN_PREFIX_COLUMNS, prefixes)));
    lines.extend(view.section("stats:", view.kv(&wan_stat_rows(view, value), 0)));
    lines
}

/// Return the WAN statistics key/value rows.
fn wan_stat_rows(view: View<'_>, value: &Value) -> Vec<(&'static str, String)> {
    let null = Value::Null;
    let stats = value.get("stats").unwrap_or(&null);
    vec![
        ("bytes sent", stats_bytes(view, stats, "BytesSent")),
        ("bytes received", stats_bytes(view, stats, "BytesReceived")),
        ("errors sent", view.field_token(stats, "ErrorsSent")),
        ("errors received", view.field_token(stats, "ErrorsReceived")),
        (
            "discards sent",
            view.field_token(stats, "DiscardPacketsSent"),
        ),
        (
            "discards received",
            view.field_token(stats, "DiscardPacketsReceived"),
        ),
    ]
}

/// Render one humanized byte-count statistic.
fn stats_bytes(view: View<'_>, stats: &Value, key: &str) -> String {
    match stats.get(key).and_then(byte_count) {
        Some(bytes) => view.string(&human_bytes(bytes)),
        None => view.unknown(),
    }
}

/// Render the fiber command.
fn fiber(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let Some(object) = value.as_object() else {
        return vec![view.muted("(no optical module)")];
    };
    if object.is_empty() {
        return vec![view.muted("(no optical module)")];
    }
    let mut lines = view.section("optical:", view.kv(&fiber_rows(view, value), 0));
    let null = Value::Null;
    let images = value.get("images").unwrap_or(&null);
    lines.extend(view.section("images:", view.table(&FIBER_IMAGE_COLUMNS, images)));
    lines
}

/// Return the fiber optical key/value rows.
fn fiber_rows(view: View<'_>, value: &Value) -> Vec<(&'static str, String)> {
    vec![
        ("status", view.field_state(value, "status")),
        ("alarm", view.field_state(value, "alarm")),
        ("rx", dbm_field(view, value, "rx_dbm")),
        ("tx", dbm_field(view, value, "tx_dbm")),
        ("temperature", suffix_field(view, value, ("temp_c", " C"))),
        ("voltage", suffix_field(view, value, ("voltage_v", " V"))),
        ("bias", suffix_field(view, value, ("bias_ma", " mA"))),
        ("vendor", view.field_token(value, "vendor")),
        ("part", view.field_token(value, "part")),
        ("last change", view.field_duration(value, "last_change_s")),
        ("onu state", view.field_state(value, "onu_state")),
        ("onu mode", view.field_token(value, "onu_mode")),
        ("olt vendor", view.field_token(value, "olt_vendor")),
        ("onu serial", view.field_token(value, "onu_serial")),
    ]
}

/// Render one numeric field with a unit suffix.
fn suffix_field(view: View<'_>, value: &Value, spec: (&str, &str)) -> String {
    let (key, suffix) = spec;
    match value.get(key) {
        Some(Value::Number(number)) => view.number(&format!("{number}{suffix}")),
        None | Some(Value::Null) => view.unknown(),
        Some(other) => view.token(other),
    }
}

/// Render the LAN command.
fn lan(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let null = Value::Null;
    let ipv4 = value.get("ipv4").unwrap_or(&null);
    let mut lines = view.section("ipv4:", view.table(&LAN_IPV4_COLUMNS, ipv4));
    lines.push(format!(
        "{}: {}",
        view.key("dhcp server"),
        view.field_bool(value, "dhcp_server")
    ));
    let pool = value.get("pool").unwrap_or(&null);
    lines.extend(view.section("pool:", view.styled_object(pool)));
    lines
}

/// Render the voice command.
fn voice(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let null = Value::Null;
    let lines = value.get("lines").unwrap_or(&null);
    let ports = value.get("ports").unwrap_or(&null);
    let mut out = view.section("lines:", view.table(&VOICE_LINE_COLUMNS, lines));
    out.extend(view.section("ports:", view.table(&VOICE_PORT_COLUMNS, ports)));
    out
}

/// Render the USB command.
fn usb(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let null = Value::Null;
    let interfaces = match value.get("Interfaces") {
        Some(Value::Object(object)) => object.get("Interface").unwrap_or(&null),
        Some(other) => other,
        None => &null,
    };
    let mut lines = vec![format!(
        "{}: {}",
        view.key("enabled"),
        view.field_bool(value, "Enable")
    )];
    lines.extend(view.section(
        "interfaces:",
        view.table(&USB_INTERFACE_COLUMNS, interfaces),
    ));
    let devices = usb_device_rows(interfaces);
    lines.extend(view.section("devices:", view.table(&USB_DEVICE_COLUMNS, &devices)));
    lines
}

/// Build the USB device table rows from the interface list.
fn usb_device_rows(interfaces: &Value) -> Value {
    let mut rows = Vec::new();
    if let Some(items) = interfaces.as_array() {
        for interface in items {
            let Some(object) = interface.as_object() else {
                continue;
            };
            let alias = field(Some(object), "Alias").cloned().unwrap_or(Value::Null);
            let Some(devices) = object.get("Devices").and_then(Value::as_array) else {
                continue;
            };
            for device in devices {
                let inner = device.get("Device").unwrap_or(device);
                rows.push(json!({
                    "interface": alias.clone(),
                    "vid": inner.get("VID").cloned().unwrap_or(Value::Null),
                    "pid": inner.get("PID").cloned().unwrap_or(Value::Null),
                }));
            }
        }
    }
    Value::Array(rows)
}

/// Render the LED read state.
fn leds(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let rows = [
        ("power_saving", view.field_bool(value, "power_saving")),
        ("mode", view.field_token(value, "mode")),
    ];
    view.kv(&rows, 0)
}

/// Render the MAC-filter view.
fn wifi_mac_filter(value: &Value, options: &HumanRender) -> Vec<String> {
    let view = View::new(options);
    let mut lines = vec![format!(
        "{}: {}",
        view.key("mode"),
        view.field_token(value, "mode")
    )];
    match value.get("mac_addresses") {
        Some(Value::Array(items)) if !items.is_empty() => {
            lines.push(format!("{}:", view.key("mac_addresses")));
            for item in items {
                lines.push(format!("  - {}", view.token(item)));
            }
        }
        _ => lines.push(format!("{}: {}", view.key("mac_addresses"), view.none())),
    }
    lines
}

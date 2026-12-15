// SPDX-License-Identifier: MIT

//! Unit tests for the generic human renderer.

use sagemcom_config::{ColorName, ColorsConfig};
use serde_json::json;

use super::{
    HumanRender, HumanView, Palette, ansi_code, render_human,
    views::{human_bytes, human_duration},
};

/// Build one plain render with the default palette.
fn plain() -> HumanRender {
    HumanRender {
        color: false,
        ..HumanRender::default()
    }
}

/// Build one colored render with the default configured palette.
fn colored() -> HumanRender {
    HumanRender {
        color: true,
        ..HumanRender::default()
    }
}

/// Build one colored render with a custom palette.
fn colored_with(colors: &ColorsConfig) -> HumanRender {
    HumanRender {
        view: HumanView::Generic,
        color: true,
        palette: Palette::from_config(colors),
    }
}

#[test]
fn test_human_string_scalar_renders_unquoted() {
    // Arrange
    let value = json!("router");

    // Act
    let text = render_human(&value, &plain());

    // Assert
    assert_eq!(text, "router");
}

#[test]
fn test_human_string_scalar_default_color_adds_no_ansi() {
    // Arrange
    let value = json!("router");

    // Act
    let text = render_human(&value, &colored());

    // Assert
    assert_eq!(text, "router");
}

#[test]
fn test_human_string_scalar_uses_configured_string_color() {
    // Arrange
    let value = json!("router");
    let colors = ColorsConfig {
        string: ColorName::Red,
        ..Default::default()
    };

    // Act
    let text = render_human(&value, &colored_with(&colors));

    // Assert
    assert_eq!(text, "\x1b[31mrouter\x1b[0m");
}

#[test]
fn test_human_number_scalar_uses_number_color() {
    // Arrange
    let value = json!(42);

    // Act
    let text = render_human(&value, &colored());

    // Assert
    assert_eq!(text, "\x1b[93m42\x1b[0m");
}

#[test]
fn test_human_true_scalar_uses_boolean_true_color() {
    // Arrange
    let value = json!(true);

    // Act
    let text = render_human(&value, &colored());

    // Assert
    assert_eq!(text, "\x1b[92mtrue\x1b[0m");
}

#[test]
fn test_human_false_scalar_uses_boolean_false_color() {
    // Arrange
    let value = json!(false);

    // Act
    let text = render_human(&value, &colored());

    // Assert
    assert_eq!(text, "\x1b[91mfalse\x1b[0m");
}

#[test]
fn test_human_null_scalar_uses_null_color() {
    // Arrange
    let value = json!(null);

    // Act
    let text = render_human(&value, &colored());

    // Assert
    assert_eq!(text, "\x1b[90mnull\x1b[0m");
}

#[test]
fn test_human_empty_object_renders_muted_none() {
    // Arrange
    let value = json!({});

    // Act
    let text = render_human(&value, &colored());

    // Assert
    assert_eq!(text, "\x1b[90m(none)\x1b[0m");
}

#[test]
fn test_human_empty_array_renders_plain_none() {
    // Arrange
    let value = json!([]);

    // Act
    let text = render_human(&value, &plain());

    // Assert
    assert_eq!(text, "(none)");
}

#[test]
fn test_human_object_aligns_values_without_color() {
    // Arrange
    let value = json!({"serial": "A1B2", "up": true});

    // Act
    let text = render_human(&value, &plain());

    // Assert
    assert_eq!(text, "serial: A1B2\nup:     true");
}

#[test]
fn test_human_object_styles_key_and_scalar_with_color() {
    // Arrange
    let value = json!({"serial": "A1B2", "up": true, "count": 2});

    // Act
    let text = render_human(&value, &colored());

    // Assert — the padding uses the plain key width, so it matches color off.
    assert_eq!(
        text,
        "\x1b[94mserial\x1b[0m: A1B2\n\x1b[94mup\x1b[0m:     \x1b[92mtrue\x1b[0m\n\x1b[94mcount\x1b[0m:  \x1b[93m2\x1b[0m"
    );
}

#[test]
fn test_human_color_off_emits_no_ansi() {
    // Arrange
    let value = json!({
        "hosts": [{"name": "a", "up": true}],
        "device": {"name": "r", "empty": []},
        "tags": ["x", 1],
        "none": null
    });

    // Act
    let text = render_human(&value, &plain());

    // Assert
    assert!(!text.contains('\u{1b}'));
    assert_eq!(
        text,
        "hosts:\n  name  up\n  a     true\ndevice:\n  name:  r\n  empty: (none)\ntags:\n  x, 1\nnone:   null"
    );
}

#[test]
fn test_human_nested_object_indents_two_spaces() {
    // Arrange
    let value = json!({"device": {"name": "r", "up": true}, "count": 1});

    // Act
    let text = render_human(&value, &plain());

    // Assert
    assert_eq!(text, "device:\n  name: r\n  up:   true\ncount:  1");
}

#[test]
fn test_human_nested_object_keeps_alignment_with_color() {
    // Arrange
    let value = json!({"device": {"name": "r", "up": true}, "count": 1});

    // Act
    let text = render_human(&value, &colored());

    // Assert
    assert_eq!(
        text,
        "\x1b[94mdevice\x1b[0m:\n  \x1b[94mname\x1b[0m: r\n  \x1b[94mup\x1b[0m:   \x1b[92mtrue\x1b[0m\n\x1b[94mcount\x1b[0m:  \x1b[93m1\x1b[0m"
    );
}

#[test]
fn test_human_object_empty_containers_render_inline_none() {
    // Arrange
    let value = json!({"a": {}, "b": []});

    // Act
    let plain_text = render_human(&value, &plain());
    let colored_text = render_human(&value, &colored());

    // Assert
    assert_eq!(plain_text, "a: (none)\nb: (none)");
    assert_eq!(
        colored_text,
        "\x1b[94ma\x1b[0m: \x1b[90m(none)\x1b[0m\n\x1b[94mb\x1b[0m: \x1b[90m(none)\x1b[0m"
    );
}

#[test]
fn test_human_object_nested_table_indents_two_spaces() {
    // Arrange
    let value = json!({
        "hosts": [
            {"name": "a", "ip": "192.0.2.1"},
            {"name": "bb", "ip": "192.0.2.2"}
        ]
    });

    // Act
    let text = render_human(&value, &plain());

    // Assert
    assert_eq!(
        text,
        "hosts:\n  name  ip\n  a     192.0.2.1\n  bb    192.0.2.2"
    );
}

#[test]
fn test_human_array_scalar_list_joins_with_commas() {
    // Arrange
    let value = json!(["a", 2, true, null]);

    // Act
    let text = render_human(&value, &plain());

    // Assert
    assert_eq!(text, "a, 2, true, null");
}

#[test]
fn test_human_array_scalar_list_styles_tokens() {
    // Arrange
    let value = json!(["a", 2, true, null]);

    // Act
    let text = render_human(&value, &colored());

    // Assert
    assert_eq!(
        text,
        "a, \x1b[93m2\x1b[0m, \x1b[92mtrue\x1b[0m, \x1b[90mnull\x1b[0m"
    );
}

#[test]
fn test_human_array_object_table_aligns_columns() {
    // Arrange
    let value = json!([
        {"name": "a", "ip": "192.0.2.1"},
        {"name": "bb", "ip": "192.0.2.2", "extra": true}
    ]);

    // Act
    let text = render_human(&value, &plain());

    // Assert
    assert_eq!(
        text,
        "name  ip         extra\na     192.0.2.1\nbb    192.0.2.2  true"
    );
}

#[test]
fn test_human_array_object_table_styles_header_and_cells() {
    // Arrange
    let value = json!([
        {"name": "a", "ip": "192.0.2.1"},
        {"name": "bb", "ip": "192.0.2.2", "extra": true}
    ]);

    // Act
    let text = render_human(&value, &colored());

    // Assert
    assert_eq!(
        text,
        concat!(
            "\x1b[96mname\x1b[0m  \x1b[96mip\x1b[0m         \x1b[96mextra\x1b[0m\n",
            "a     192.0.2.1\n",
            "bb    192.0.2.2  \x1b[92mtrue\x1b[0m"
        )
    );
}

#[test]
fn test_human_array_object_table_styles_compact_json_cells_as_string() {
    // Arrange
    let value = json!([{"a": {"b": 1}, "c": [1, 2]}]);
    let colors = ColorsConfig {
        string: ColorName::Red,
        ..Default::default()
    };

    // Act
    let text = render_human(&value, &colored_with(&colors));

    // Assert
    assert_eq!(
        text,
        concat!(
            "\x1b[96ma\x1b[0m        \x1b[96mc\x1b[0m\n",
            "\x1b[31m{\"b\":1}\x1b[0m  \x1b[31m[1,2]\x1b[0m"
        )
    );
}

#[test]
fn test_human_array_object_table_renders_each_scalar_type() {
    // Arrange
    let value = json!([{"number": 1, "off": false, "empty": null, "name": "x"}]);

    // Act
    let text = render_human(&value, &plain());

    // Assert
    assert_eq!(text, "number  off    empty  name\n1       false  null   x");
}

#[test]
fn test_human_array_object_table_without_columns_renders_none() {
    // Arrange
    let value = json!([{}]);

    // Act
    let plain_text = render_human(&value, &plain());
    let colored_text = render_human(&value, &colored());

    // Assert
    assert_eq!(plain_text, "(none)");
    assert_eq!(colored_text, "\x1b[90m(none)\x1b[0m");
}

#[test]
fn test_human_array_mixed_renders_bullet_lines() {
    // Arrange
    let value = json!([1, {"a": 1}, "x"]);

    // Act
    let text = render_human(&value, &plain());

    // Assert
    assert_eq!(text, "- 1\n- {\"a\":1}\n- x");
}

#[test]
fn test_human_array_mixed_styles_scalars_and_containers() {
    // Arrange
    let value = json!([1, {"a": 1}]);
    let colors = ColorsConfig {
        string: ColorName::Red,
        ..Default::default()
    };

    // Act
    let text = render_human(&value, &colored_with(&colors));

    // Assert
    assert_eq!(text, "- \x1b[93m1\x1b[0m\n- \x1b[31m{\"a\":1}\x1b[0m");
}

#[test]
fn test_human_write_payload_renders_object_and_actions_table() {
    // Arrange
    let value = json!({
        "dry_run": true,
        "actions": [{"method": "setValue", "xpath": "Device/WiFi", "value": true}]
    });

    // Act
    let text = render_human(&value, &plain());

    // Assert
    assert_eq!(
        text,
        concat!(
            "dry_run: true\n",
            "actions:\n",
            "  method    xpath        value\n",
            "  setValue  Device/WiFi  true"
        )
    );
}

#[test]
fn test_human_ansi_code_maps_every_color_name() {
    // Arrange
    let names = [
        ColorName::Default,
        ColorName::Black,
        ColorName::Red,
        ColorName::Green,
        ColorName::Yellow,
        ColorName::Blue,
        ColorName::Magenta,
        ColorName::Cyan,
        ColorName::White,
        ColorName::BrightRed,
        ColorName::BrightGreen,
        ColorName::BrightYellow,
        ColorName::BrightBlue,
        ColorName::BrightMagenta,
        ColorName::BrightCyan,
        ColorName::BrightWhite,
        ColorName::Grey,
        ColorName::BrightBlack,
    ];

    // Act
    let codes = names.map(ansi_code);

    // Assert
    assert_eq!(
        codes,
        [
            "", "30", "31", "32", "33", "34", "35", "36", "37", "91", "92", "93", "94", "95", "96",
            "97", "90", "90"
        ]
    );
}

#[test]
fn test_human_palette_maps_every_configured_role() {
    // Arrange
    let colors = ColorsConfig {
        heading: ColorName::Black,
        key: ColorName::Red,
        string: ColorName::Green,
        number: ColorName::Yellow,
        boolean_true: ColorName::Blue,
        boolean_false: ColorName::Magenta,
        null: ColorName::Cyan,
        info: ColorName::White,
        ok: ColorName::BrightRed,
        warn: ColorName::BrightGreen,
        error: ColorName::BrightYellow,
        muted: ColorName::BrightBlue,
    };

    // Act
    let palette = Palette::from_config(&colors);

    // Assert
    assert_eq!(
        [
            palette.heading,
            palette.key,
            palette.string,
            palette.number,
            palette.boolean_true,
            palette.boolean_false,
            palette.null,
            palette.info,
            palette.ok,
            palette.warn,
            palette.error,
            palette.muted,
        ],
        [
            "30", "31", "32", "33", "34", "35", "36", "37", "91", "92", "93", "94"
        ]
    );
}

#[test]
fn test_human_default_palette_comes_from_config_defaults() {
    // Arrange
    let expected = Palette::from_config(&ColorsConfig::default());

    // Act
    let default_palette = Palette::default();
    let default_render = HumanRender::default();

    // Assert
    assert_eq!(default_palette, expected);
    assert_eq!(
        [
            default_palette.heading,
            default_palette.key,
            default_palette.string,
            default_palette.number,
            default_palette.boolean_true,
            default_palette.boolean_false,
            default_palette.null,
            default_palette.info,
            default_palette.ok,
            default_palette.warn,
            default_palette.error,
            default_palette.muted,
        ],
        [
            "96", "94", "", "93", "92", "91", "90", "96", "92", "93", "91", "90"
        ]
    );
    assert_eq!(
        default_render,
        HumanRender {
            view: HumanView::Generic,
            color: false,
            palette: expected,
        }
    );
    assert_eq!(HumanView::default(), HumanView::Generic);
}

#[test]
fn test_human_custom_heading_changes_table_ansi() {
    // Arrange
    let value = json!([{"name": "a"}, {"name": "bb"}]);
    let colors = ColorsConfig {
        heading: ColorName::Red,
        ..Default::default()
    };

    // Act
    let text = render_human(&value, &colored_with(&colors));

    // Assert — the default heading would be 96 (bright cyan).
    assert_eq!(text, "\x1b[31mname\x1b[0m\na\nbb");
}

#[test]
fn test_human_custom_key_and_string_colors_change_object_ansi() {
    // Arrange
    let value = json!({"name": "x"});
    let colors = ColorsConfig {
        key: ColorName::Red,
        string: ColorName::BrightCyan,
        ..Default::default()
    };

    // Act
    let text = render_human(&value, &colored_with(&colors));

    // Assert
    assert_eq!(text, "\x1b[31mname\x1b[0m: \x1b[96mx\x1b[0m");
}

#[test]
fn test_human_palette_style_roles_with_color_off_adds_no_ansi() {
    // Arrange
    let palette = Palette::default();

    // Act
    let styled = (
        palette.style_key(false, "key"),
        palette.style_error(false, "error"),
        palette.style_warn(false, "warn"),
    );

    // Assert
    assert_eq!(
        styled,
        ("key".to_owned(), "error".to_owned(), "warn".to_owned())
    );
}

#[test]
fn test_human_palette_style_roles_use_role_codes_with_color_on() {
    // Arrange
    let colors = ColorsConfig {
        key: ColorName::Cyan,
        error: ColorName::Green,
        warn: ColorName::Red,
        ..Default::default()
    };
    let palette = Palette::from_config(&colors);

    // Act
    let styled = (
        palette.style_key(true, "key"),
        palette.style_error(true, "error"),
        palette.style_warn(true, "warn"),
    );

    // Assert
    assert_eq!(
        styled,
        (
            "\x1b[36mkey\x1b[0m".to_owned(),
            "\x1b[32merror\x1b[0m".to_owned(),
            "\x1b[31mwarn\x1b[0m".to_owned()
        )
    );
}

#[test]
fn test_human_palette_style_role_default_color_adds_no_ansi() {
    // Arrange
    let colors = ColorsConfig {
        key: ColorName::Default,
        ..Default::default()
    };
    let palette = Palette::from_config(&colors);

    // Act
    let styled = palette.style_key(true, "key");

    // Assert
    assert_eq!(styled, "key");
}

/// Build one plain render for one selection view.
fn view_plain(view: HumanView) -> HumanRender {
    HumanRender {
        view,
        color: false,
        ..HumanRender::default()
    }
}

/// Build one colored render for one selection view.
fn view_colored(view: HumanView) -> HumanRender {
    HumanRender {
        view,
        color: true,
        ..HumanRender::default()
    }
}

/// Build one colored render for one selection view with custom colors.
fn view_colored_with(view: HumanView, colors: &ColorsConfig) -> HumanRender {
    HumanRender {
        view,
        color: true,
        palette: Palette::from_config(colors),
    }
}

#[test]
fn test_human_duration_formats_every_unit() {
    // Act
    let texts = [
        human_duration(0),
        human_duration(59),
        human_duration(60),
        human_duration(3600),
        human_duration(90_061),
    ];

    // Assert
    assert_eq!(texts, ["0s", "59s", "1m 0s", "1h 0m 0s", "1d 1h 1m 1s"]);
}

#[test]
fn test_human_bytes_formats_every_unit() {
    // Act
    let texts = [
        human_bytes(0),
        human_bytes(1023),
        human_bytes(1024),
        human_bytes(1_048_576),
        human_bytes(21_749_412_855),
    ];

    // Assert
    assert_eq!(texts, ["0 B", "1023 B", "1.0 KiB", "1.0 MiB", "20.3 GiB"]);
}

#[test]
fn test_human_view_status_plain_renders_the_summary() {
    // Arrange
    let value = json!({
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
            "ipv6_prefix": ["2001:db8::/56"]
        },
        "fiber": {"status": "UP", "rx_dbm": -19.8, "tx_dbm": 3.2, "alarm": "NO_ALARM"},
        "wifi": [{"alias": "RADIO2G4", "ssid": "home", "on": true, "status": "UP"}],
        "hosts_active": 1,
        "hosts_known": 2
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::Status));

    // Assert
    assert_eq!(
        text,
        r"FAST3896  firmware sw1.2.3  serial SER-1
uptime: 1h 0m 0s
cpu: 12%  memory: 75%  temp: 42 C
wan:
  status:  UP
  ipv4:    203.0.113.7
  gateway: 203.0.113.1
  dns:     203.0.113.53
  ipv6:    2001:db8::/56
fiber:
  status: UP
  rx:     -19.8 dBm
  tx:     3.2 dBm
  alarm:  NO_ALARM
wifi:
  alias     ssid  on    status
  RADIO2G4  home  true  UP
hosts: 1 active, 2 known"
    );
}

#[test]
fn test_human_view_status_color_styles_states_and_never_leaks_ansi_plain() {
    // Arrange
    let value = json!({
        "model": "FAST3896", "fw": "sw1.2.3", "serial": "SER-1",
        "uptime_s": 60, "cpu_pct": 1, "mem_used_pct": 2.0, "temp_c": 3,
        "wan": {"status": "DOWN", "ipv4": "192.0.2.1", "gw": "192.0.2.254",
                "dns": "192.0.2.53", "ipv6_prefix": []},
        "fiber": {"status": "UP", "rx_dbm": -20.0, "tx_dbm": 3.0, "alarm": "LOS"},
        "wifi": [{"alias": "A", "ssid": "s", "on": false, "status": "UP"}],
        "hosts_active": 0, "hosts_known": 0
    });

    // Act
    let colored_text = render_human(&value, &view_colored(HumanView::Status));
    let plain_text = render_human(&value, &view_plain(HumanView::Status));

    // Assert
    assert!(colored_text.contains("\x1b[93mDOWN\x1b[0m"));
    assert!(colored_text.contains("\x1b[92mUP\x1b[0m"));
    assert!(colored_text.contains("\x1b[91mLOS\x1b[0m"));
    assert!(colored_text.contains("\x1b[91mfalse\x1b[0m"));
    assert!(!plain_text.contains('\u{1b}'));
    assert!(plain_text.contains("status:  DOWN"));
    assert!(plain_text.contains("alarm:  LOS"));
}

#[test]
fn test_human_view_info_plain_renders_blocks_and_processes() {
    // Arrange
    let value = json!({
        "ModelName": "FAST3896",
        "SoftwareVersion": "sw1.2.3",
        "SerialNumber": "SER-1",
        "UpTime": 3600,
        "SimpleLogs": true,
        "Country": "CH",
        "MemoryStatus": {"Total": 200, "Available": 50},
        "CPUUsage": 12,
        "Temperatures": [42],
        "Processes": [
            {"PID": 11, "Command": "xmo", "Size": 100, "CPUTime": 7, "State": "Running"}
        ]
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::Info));

    // Assert
    assert_eq!(
        text,
        r"device:
  ModelName:       FAST3896
  SoftwareVersion: sw1.2.3
  SerialNumber:    SER-1
  UpTime:          1h 0m 0s
  SimpleLogs:      true
  Country:         CH
memory:
  total:     200
  available: 50
  used:      75%
cpu: 12%
temperatures: 42
processes:
  PID  Command  Size  CPUTime  State
  11   xmo      100   7        Running"
    );
}

#[test]
fn test_human_view_hosts_plain_renders_aligned_table() {
    // Arrange
    let value = json!([
        {"uid": 1, "name": "laptop", "ip": "192.0.2.10", "mac": "AA:BB:CC:00:00:01",
         "active": true, "link": "Ethernet:AA:BB:CC:00:00:01", "type": "COMPUTER",
         "lease_s": 3600},
        {"uid": 3, "name": "AA:BB:CC:00:00:03", "ip": null, "mac": "AA:BB:CC:00:00:03",
         "active": false, "link": "", "type": null, "lease_s": null}
    ]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::Hosts));

    // Assert
    assert_eq!(
        text,
        r"uid  name               ip          mac                active  link                        type      lease
1    laptop             192.0.2.10  AA:BB:CC:00:00:01  true    Ethernet:AA:BB:CC:00:00:01  COMPUTER  1h 0m 0s
3    AA:BB:CC:00:00:03  -           AA:BB:CC:00:00:03  false   -                           -         -"
    );
}

#[test]
fn test_human_view_hosts_color_styles_header_and_booleans() {
    // Arrange
    let value = json!([{"uid": 1, "name": "laptop", "active": true, "lease_s": 60}]);

    // Act
    let text = render_human(&value, &view_colored(HumanView::Hosts));

    // Assert
    assert!(text.contains("\x1b[96muid\x1b[0m"));
    assert!(text.contains("\x1b[92mtrue\x1b[0m"));
    assert!(text.contains("\x1b[90m-\x1b[0m"));
}

#[test]
fn test_human_view_host_show_plain_renders_key_value_block() {
    // Arrange
    let value = json!({
        "uid": 1,
        "UserFriendlyName": "laptop",
        "IPAddress": "192.0.2.10",
        "Active": true,
        "LeaseTimeRemaining": 3600,
        "UnblockHoursCount": 4
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::HostShow));

    // Assert
    assert_eq!(
        text,
        r"uid:                1
UserFriendlyName:   laptop
IPAddress:          192.0.2.10
Active:             true
LeaseTimeRemaining: 1h 0m 0s
UnblockHoursCount:  4"
    );
}

#[test]
fn test_human_view_wan_plain_renders_tables_and_humanized_stats() {
    // Arrange
    let value = json!({
        "status": "UP",
        "ifname": "ppp0",
        "link_up_s": 88_255,
        "ipv4": [{"IPAddress": "203.0.113.7", "SubnetMask": "255.255.255.0",
                  "IPGateway": "203.0.113.1", "Dns": "203.0.113.53",
                  "AddressingType": "IPCP", "Status": "ENABLED"}],
        "ipv6": [{"IPAddress": "2001:db8::1", "Origin": "AUTOCONFIGURED",
                  "IPAddressStatus": "PREFERRED"}],
        "ipv6_prefixes": [{"Prefix": "2001:db8::/56", "Origin": "ROUTERADVERTISEMENT",
                           "PrefixStatus": "PREFERRED"}],
        "stats": {"BytesSent": "21749412855", "BytesReceived": "23318811268",
                  "ErrorsSent": 0, "ErrorsReceived": 0,
                  "DiscardPacketsSent": 0, "DiscardPacketsReceived": 0}
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::Wan));

    // Assert
    assert_eq!(
        text,
        r"status: UP
interface: ppp0
link up: 1d 0h 30m 55s
ipv4:
  ip           subnet         gateway      dns           addressing  status
  203.0.113.7  255.255.255.0  203.0.113.1  203.0.113.53  IPCP        ENABLED
ipv6:
  ip           origin          status
  2001:db8::1  AUTOCONFIGURED  PREFERRED
ipv6 prefixes:
  prefix         origin               status
  2001:db8::/56  ROUTERADVERTISEMENT  PREFERRED
stats:
  bytes sent:        20.3 GiB
  bytes received:    21.7 GiB
  errors sent:       0
  errors received:   0
  discards sent:     0
  discards received: 0"
    );
}

#[test]
fn test_human_view_fiber_plain_renders_optical_metrics_and_images() {
    // Arrange
    let value = json!({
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
        "images": [{"version": "v1", "active": true, "committed": true}]
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::Fiber));

    // Assert
    assert_eq!(
        text,
        r"optical:
  status:      UP
  alarm:       NO_ALARM
  rx:          -19.8 dBm
  tx:          3.2 dBm
  temperature: 45.0 C
  voltage:     3.3 V
  bias:        6.5 mA
  vendor:      ACME
  part:        PN-1
  last change: 2m 0s
  onu state:   OPERATION
  onu mode:    ONU
  olt vendor:  ALCL
  onu serial:  SN123
images:
  version  active  committed
  v1       true    true"
    );
}

#[test]
fn test_human_view_fiber_empty_object_renders_missing_module() {
    // Arrange
    let value = json!({});

    // Act
    let text = render_human(&value, &view_plain(HumanView::Fiber));

    // Assert
    assert_eq!(text, "(no optical module)");
}

#[test]
fn test_human_view_lan_plain_renders_ipv4_pool_and_dhcp() {
    // Arrange
    let value = json!({
        "ipv4": [{"IPAddress": "192.168.1.1", "SubnetMask": "255.255.255.0",
                  "AddressingType": "Static"}],
        "dhcp_server": true,
        "pool": {
            "Enable": true, "Status": "Enabled",
            "IPInterface": "Device/IP/Interfaces/Interface[IP_BR_LAN]",
            "MinAddress": "192.168.1.10", "MaxAddress": "192.168.1.200",
            "SubnetMask": "255.255.255.0", "IPRouters": "192.168.1.1",
            "DNSServers": "192.168.1.1", "DomainName": "lan",
            "LeaseTime": 86400
        }
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::Lan));

    // Assert
    assert_eq!(
        text,
        r"ipv4:
  ip           subnet         addressing
  192.168.1.1  255.255.255.0  Static
dhcp server: true
pool:
  Enable:      true
  Status:      Enabled
  IPInterface: Device/IP/Interfaces/Interface[IP_BR_LAN]
  MinAddress:  192.168.1.10
  MaxAddress:  192.168.1.200
  SubnetMask:  255.255.255.0
  IPRouters:   192.168.1.1
  DNSServers:  192.168.1.1
  DomainName:  lan
  LeaseTime:   1d 0h 0m 0s"
    );
}

#[test]
fn test_human_view_dns_plain_renders_servers_relay_and_forwardings() {
    // Arrange
    let value = json!({
        "hostnames": "router",
        "local_domains": "lan",
        "servers": [{"Alias": "Cloudflare", "Enable": true, "Status": "Enabled",
                     "DNSServer": "1.1.1.1", "Type": "Static"}],
        "relay": {"Enable": false, "Status": "Disabled", "ForwardedQueries": 0},
        "forwardings": [{"uid": 1, "server": "9.9.9.9", "enable": true},
                        {"uid": 2, "server": "", "enable": false}]
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::Dns));

    // Assert
    assert_eq!(
        text,
        r"hostnames: router
local_domains: lan
servers:
  alias       enable  status   server   type
  Cloudflare  true    Enabled  1.1.1.1  Static
relay:
  Enable:           false
  Status:           Disabled
  ForwardedQueries: 0
forwardings:
  uid  server   enable
  1    9.9.9.9  true
  2    -        false"
    );
}

#[test]
fn test_human_view_time_and_leds_plain_render_aligned_objects() {
    // Arrange
    let time = json!({
        "CurrentLocalTime": "2026-12-07T16:04:58+01:00",
        "TimeZone": "CET",
        "NTPServer": "pool.ntp.org",
        "Enable": true,
        "Offset": 1
    });
    let leds = json!({"power_saving": false, "mode": "Auto"});

    // Act
    let time_text = render_human(&time, &view_plain(HumanView::Time));
    let leds_text = render_human(&leds, &view_plain(HumanView::Leds));

    // Assert
    assert_eq!(
        time_text,
        r"CurrentLocalTime: 2026-12-07T16:04:58+01:00
TimeZone:         CET
NTPServer:        pool.ntp.org
Enable:           true
Offset:           1"
    );
    assert_eq!(leds_text, "power_saving: false\nmode:         Auto");
}

#[test]
fn test_human_view_voice_plain_renders_line_and_port_tables() {
    // Arrange
    let value = json!({
        "lines": [{"uid": 1, "Enable": true, "Status": "Up",
                   "DirectoryNumber": "+4155", "CallState": "Idle"}],
        "ports": [{"Alias": "FXS1", "PhyInterfaceType": "FXS", "Status": "Up",
                   "Description": "Phone 1"}]
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::Voice));

    // Assert
    assert_eq!(
        text,
        r"lines:
  uid  enable  status  number  call_state
  1    true    Up      +4155   Idle
ports:
  alias  type  status  description
  FXS1   FXS   Up      Phone 1"
    );
}

#[test]
fn test_human_view_usb_plain_renders_interface_and_device_tables() {
    // Arrange
    let value = json!({
        "Enable": true,
        "Interfaces": {"Interface": [{
            "Alias": "USB1", "Status": "Up",
            "Devices": [{"Device": {"VID": "1d6b", "PID": "0002"}}]
        }]}
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::Usb));

    // Assert
    assert_eq!(
        text,
        r"enabled: true
interfaces:
  alias  status
  USB1   Up
devices:
  interface  vid   pid
  USB1       1d6b  0002"
    );
}

#[test]
fn test_human_view_login_and_logout_plain_render_descriptive_lines() {
    // Arrange
    let login = json!({"ok": true, "host": "http://192.0.2.1", "user": "admin", "session_id": 7});
    let logout = json!({"ok": true});

    // Act
    let login_text = render_human(&login, &view_plain(HumanView::Login));
    let logout_text = render_human(&logout, &view_plain(HumanView::Logout));

    // Assert
    assert_eq!(login_text, "logged in to http://192.0.2.1 as admin");
    assert_eq!(logout_text, "logged out");
}

#[test]
fn test_human_view_login_and_logout_color_use_info_and_ok_roles() {
    // Arrange
    let login = json!({"ok": true, "host": "http://192.0.2.1", "user": "admin"});
    let logout = json!({"ok": true});

    // Act
    let login_text = render_human(&login, &view_colored(HumanView::Login));
    let logout_text = render_human(&logout, &view_colored(HumanView::Logout));

    // Assert
    assert_eq!(
        login_text,
        "\x1b[96mlogged in to http://192.0.2.1 as admin\x1b[0m"
    );
    assert_eq!(logout_text, "\x1b[92mlogged out\x1b[0m");
}

#[test]
fn test_human_view_wifi_list_plain_renders_table() {
    // Arrange
    let value = json!([{
        "alias": "WL_PRIV_5G", "ssid": "home-5g", "ap": "PRIV1", "band": "5GHz",
        "channel": 36, "enabled": true, "status": "UP", "clients": 2,
        "security": "WPA2_PERSONAL", "password": "***"
    }]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::WifiList));

    // Assert
    assert_eq!(
        text,
        r"alias       ssid     ap     band  channel  enabled  status  clients  security       password
WL_PRIV_5G  home-5g  PRIV1  5GHz  36       true     UP      2        WPA2_PERSONAL  ***"
    );
}

#[test]
fn test_human_view_wifi_show_plain_renders_single_row_table() {
    // Arrange
    let value = json!({
        "alias": "WL_PRIV_5G", "ssid": "home-5g", "ap": "PRIV1", "band": "5GHz",
        "channel": 36, "enabled": true, "status": "UP", "clients": 2,
        "security": "WPA2_PERSONAL", "password": "***"
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::WifiShow));

    // Assert
    assert_eq!(
        text,
        r"alias       ssid     ap     band  channel  enabled  status  clients  security       password
WL_PRIV_5G  home-5g  PRIV1  5GHz  36       true     UP      2        WPA2_PERSONAL  ***"
    );
}

#[test]
fn test_human_view_wifi_radios_plain_renders_table() {
    // Arrange
    let value = json!([{
        "Alias": "RADIO5G", "Enable": true, "Status": "Up",
        "OperatingFrequencyBand": "5GHz", "OperatingStandards": "a,ac,ax",
        "Channel": 36, "AutoChannelEnable": false,
        "OperatingChannelBandwidth": "80MHz", "TransmitPower": 100,
        "MaxBitRate": 1200
    }]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::WifiRadios));

    // Assert
    assert_eq!(
        text,
        r"alias    enable  status  band  standards  channel  auto_channel  bandwidth  tx_power  max_bitrate
RADIO5G  true    Up      5GHz  a,ac,ax    36       false         80MHz      100       1200"
    );
}

#[test]
fn test_human_view_wifi_clients_plain_renders_table() {
    // Arrange
    let value = json!([{
        "name": "laptop", "mac": "aa:bb:cc:00:00:01", "ip": "192.0.2.10",
        "ap": "PRIV1", "ssid": "home-5g", "signal_dbm": -55,
        "down_kbps": 866_000, "up_kbps": 433_000, "std": "802.11ax", "active": true
    }]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::WifiClients));

    // Assert
    assert_eq!(
        text,
        r"name    mac                ip          ap     ssid     signal  down    up      std       active
laptop  aa:bb:cc:00:00:01  192.0.2.10  PRIV1  home-5g  -55     866000  433000  802.11ax  true"
    );
}

#[test]
fn test_human_view_wifi_steering_plain_renders_nested_object() {
    // Arrange
    let value = json!({
        "enable": true, "status": "DISABLED", "bsd_scheme": 2,
        "bss_transition": true, "legacy_band_steering": true,
        "bounce_detection": {"window_time": 180, "counts": 2, "dwell_time": 1800},
        "phy_rate": 0, "airtime_slowest_link": 0, "message_level_debug": false
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::WifiSteering));

    // Assert
    assert_eq!(
        text,
        r"enable:               true
status:               DISABLED
bsd_scheme:           2
bss_transition:       true
legacy_band_steering: true
bounce_detection:
  window_time: 180
  counts:      2
  dwell_time:  1800
phy_rate:             0
airtime_slowest_link: 0
message_level_debug:  false"
    );
}

#[test]
fn test_human_view_wifi_mac_filter_plain_renders_mode_and_bullets() {
    // Arrange
    let value =
        json!({"mode": "BLACKLIST", "mac_addresses": ["aa:bb:cc:00:00:01", "aa:bb:cc:00:00:09"]});

    // Act
    let text = render_human(&value, &view_plain(HumanView::WifiMacFilter));

    // Assert
    assert_eq!(
        text,
        r"mode: BLACKLIST
mac_addresses:
  - aa:bb:cc:00:00:01
  - aa:bb:cc:00:00:09"
    );
}

#[test]
fn test_human_view_wifi_mac_filter_empty_list_renders_none() {
    // Arrange
    let value = json!({"mode": "DISABLED", "mac_addresses": []});

    // Act
    let text = render_human(&value, &view_plain(HumanView::WifiMacFilter));

    // Assert
    assert_eq!(text, "mode: DISABLED\nmac_addresses: (none)");
}

#[test]
fn test_human_view_wifi_radio_advanced_plain_renders_object() {
    // Arrange
    let value = json!({
        "auto_channel_refresh_period": 900, "extension_channel": "AUTO",
        "guard_interval": "AUTO", "beacon_period": 100, "dtim_period": 1,
        "fragmentation_threshold": 2346, "rts_threshold": 2347,
        "retry_limit": 7, "long_retry_limit": 6, "preamble_type": "AUTO",
        "packet_aggregation_enable": true, "mcs": -1
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::WifiRadioAdvanced));

    // Assert
    assert_eq!(
        text,
        r"auto_channel_refresh_period: 900
extension_channel:           AUTO
guard_interval:              AUTO
beacon_period:               100
dtim_period:                 1
fragmentation_threshold:     2346
rts_threshold:               2347
retry_limit:                 7
long_retry_limit:            6
preamble_type:               AUTO
packet_aggregation_enable:   true
mcs:                         -1"
    );
}

#[test]
fn test_human_view_dhcp_leases_plain_humanizes_lease() {
    // Arrange
    let value = json!([{"name": "laptop", "ip": "192.0.2.10",
                        "mac": "aa:bb:cc:00:00:01", "lease_s": 3600, "active": true}]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::DhcpLeases));

    // Assert
    assert_eq!(
        text,
        r"name    ip          mac                lease     active
laptop  192.0.2.10  aa:bb:cc:00:00:01  1h 0m 0s  true"
    );
}

#[test]
fn test_human_view_dhcp_reservations_plain_renders_table() {
    // Arrange
    let value = json!([{"alias": "RES_1", "mac": "AA:BB:CC:00:00:01",
                        "ip": "192.0.2.50", "enabled": true}]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::DhcpReservations));

    // Assert
    assert_eq!(
        text,
        r"alias  mac                ip          enabled
RES_1  AA:BB:CC:00:00:01  192.0.2.50  true"
    );
}

#[test]
fn test_human_view_portfw_plain_renders_table() {
    // Arrange
    let value = json!([{
        "uid": 1, "alias": "PORTFW_RULE_1", "enabled": true, "status": "Enabled",
        "proto": "TCP", "ext_port": "443", "int_port": 8443, "ip": "192.0.2.10",
        "remote": null, "desc": "web"
    }]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::Portfw));

    // Assert
    assert_eq!(
        text,
        r"uid  alias          enabled  status   proto  ext_port  int_port  ip          remote  desc
1    PORTFW_RULE_1  true     Enabled  TCP    443       8443      192.0.2.10  -       web"
    );
}

#[test]
fn test_human_view_dmz_and_firewall_plain_render_blocks_and_table() {
    // Arrange
    let dmz = json!({"enabled": true, "status": "Enabled",
                     "ip": "192.0.2.20", "mac": "AA:BB:CC:00:00:20"});
    let firewall = json!({
        "Enable": true, "Config": "MEDIUM", "AdvancedLevel": "LOW", "Type": "IPv4",
        "PortScanDetection": true, "BlockFragmentedIPPackets": false,
        "levels": ["LOW", "MEDIUM"],
        "interfaces": [{"uid": 1, "iface": "IP_DATA", "RespondToPing4": false,
                        "RespondToPing6": true, "EnableIpSourceCheck": true}]
    });

    // Act
    let dmz_text = render_human(&dmz, &view_plain(HumanView::Dmz));
    let firewall_text = render_human(&firewall, &view_plain(HumanView::Firewall));

    // Assert
    assert_eq!(
        dmz_text,
        r"enabled: true
status:  Enabled
ip:      192.0.2.20
mac:     AA:BB:CC:00:00:20"
    );
    assert_eq!(
        firewall_text,
        r"enable:              true
config:              MEDIUM
advanced level:      LOW
type:                IPv4
port scan detection: true
block fragmented:    false
levels:              LOW, MEDIUM
interfaces:
  uid  iface    respond_ping4  respond_ping6  ip_source_check
  1    IP_DATA  false          true           true"
    );
}

#[test]
fn test_human_view_ddns_and_upnp_plain_render_mappings() {
    // Arrange
    let ddns = json!({
        "clients": [{"uid": 1, "Enable": true, "Username": "user", "Password": "",
                     "LastUpdateStatus": "OK",
                     "hostnames": ["home.example", "x.example"]}],
        "services": ["dyndns", "noip"]
    });
    let upnp = json!({
        "enabled": true, "igd": true,
        "mappings": [{"uid": 10, "alias": "UPNP_1", "ext_port": "5000-5010",
                      "int_port": 5000, "ip": "192.0.2.30",
                      "enabled": null, "proto": null}]
    });

    // Act
    let ddns_text = render_human(&ddns, &view_plain(HumanView::Ddns));
    let upnp_text = render_human(&upnp, &view_plain(HumanView::Upnp));

    // Assert
    assert_eq!(
        ddns_text,
        r"services: dyndns, noip
clients:
  uid  enable  username  password  last_update_status  hostnames
  1    true    user      -         OK                  home.example, x.example"
    );
    assert_eq!(
        upnp_text,
        r"enabled: true
igd:     true
mappings:
  uid  alias   ext_port   int_port  ip          enabled  proto
  10   UPNP_1  5000-5010  5000      192.0.2.30  -        -"
    );
}

#[test]
fn test_human_view_diag_arp_and_speedtest_plain_render() {
    // Arrange
    let arp = json!([{
        "Alias": "Br0", "IPAddress": "192.0.2.10",
        "PhysAddress": "AA:BB:CC:00:00:01", "Status": "Reachable",
        "Interface": "Device/IP/Interfaces/Interface[Alias=\"IP_BR_LAN\"]"
    }]);
    let speedtest = json!({
        "Enable": true, "Status": "Complete", "DiagnosticsState": "Complete",
        "Download": 10.5, "Upload": 1.5, "Latency": 10,
        "SelectedServerAddress": "speedtest.example:8080",
        "SelectedServerName": "speedtest.example",
        "History": {"Timestamp": "1700000000,1700000100",
                    "SelectedServerAddress": "a,b", "BlockTraffic": "false,true",
                    "Latency": "10,20", "Upload": "1.5,2.5", "Download": "10.5,20.5"}
    });

    // Act
    let arp_text = render_human(&arp, &view_plain(HumanView::DiagArp));
    let speed_text = render_human(&speedtest, &view_plain(HumanView::DiagSpeedtestResults));

    // Assert
    assert_eq!(
        arp_text,
        r#"alias  ip          mac                status     interface
Br0    192.0.2.10  AA:BB:CC:00:00:01  Reachable  Device/IP/Interfaces/Interface[Alias="IP_BR_LAN"]"#
    );
    assert_eq!(
        speed_text,
        r"Enable:                true
Status:                Complete
DiagnosticsState:      Complete
Download:              10.5
Upload:                1.5
Latency:               10
SelectedServerAddress: speedtest.example:8080
SelectedServerName:    speedtest.example
History:
  Timestamp:             1700000000,1700000100
  SelectedServerAddress: a,b
  BlockTraffic:          false,true
  Latency:               10,20
  Upload:                1.5,2.5
  Download:              10.5,20.5"
    );
}

#[test]
fn test_human_view_describe_plain_renders_rows_and_error() {
    // Arrange
    let single = json!({
        "xpath": "Device/Firewall/Config", "value": "LOW", "type": "int32",
        "writable": true, "kind": "config", "enum": ["LOW", "HIGH"],
        "min-value": 0, "max-value": 4, "default": "LOW"
    });
    let multiple = json!([
        single,
        {"xpath": "Device/NoSuchLeaf", "error": "XMO_UNKNOWN_PATH_ERR"}
    ]);

    // Act
    let single_text = render_human(&single, &view_plain(HumanView::Describe));
    let multiple_text = render_human(&multiple, &view_plain(HumanView::Describe));

    // Assert
    assert_eq!(
        single_text,
        r"xpath:     Device/Firewall/Config
value:     LOW
type:      int32
writable:  true
kind:      config
enum:      LOW, HIGH
min-value: 0
max-value: 4
default:   LOW"
    );
    assert_eq!(
        multiple_text,
        r"xpath:     Device/Firewall/Config
value:     LOW
type:      int32
writable:  true
kind:      config
enum:      LOW, HIGH
min-value: 0
max-value: 4
default:   LOW

xpath: Device/NoSuchLeaf
error: XMO_UNKNOWN_PATH_ERR"
    );
}

#[test]
fn test_human_view_tree_plain_renders_indented_shape() {
    // Arrange
    let depth_one = json!({"DeviceInfo": "{2 keys}", "Hosts": "[1 items]"});
    let depth_two = json!({
        "DeviceInfo": {"SerialNumber": "SER-DEEP", "UpTime": 100},
        "Hosts": {"_len": 1, "_ids": ["laptop"], "_item": "{4 keys}"}
    });

    // Act
    let one_text = render_human(&depth_one, &view_plain(HumanView::Tree));
    let two_text = render_human(&depth_two, &view_plain(HumanView::Tree));

    // Assert
    assert_eq!(one_text, "DeviceInfo: {2 keys}\nHosts:      [1 items]");
    assert_eq!(
        two_text,
        r"DeviceInfo:
  SerialNumber: SER-DEEP
  UpTime:       100
Hosts:
  [1 items]
  ids: laptop
  item: {4 keys}"
    );
}

#[test]
fn test_human_view_commands_plain_renders_table() {
    // Arrange
    let value = json!([{"cmd": "status", "args": [], "opts": [],
                        "help": "Return a one-shot health summary."}]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::Commands));

    // Assert
    assert_eq!(
        text,
        r"cmd     args  opts  help
status  -     -     Return a one-shot health summary."
    );
}

#[test]
fn test_human_view_get_scalar_plain_renders_raw_value_and_container_fallback() {
    // Arrange
    let scalar = json!(100);
    let list = json!(["laptop", "phone"]);

    // Act
    let scalar_text = render_human(&scalar, &view_plain(HumanView::GetScalar));
    let list_text = render_human(&list, &view_plain(HumanView::GetScalar));

    // Assert
    assert_eq!(scalar_text, "100");
    assert_eq!(list_text, "laptop, phone");
}

#[test]
fn test_human_view_get_multi_plain_renders_aligned_keys_and_errors() {
    // Arrange
    let value = json!({
        "Device/DeviceInfo/SerialNumber": "SER-1",
        "Device/DeviceInfo/UpTime": 100,
        "Device/NoSuchLeaf": {"error": "XMO_UNKNOWN_PATH_ERR"}
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::GetMulti));

    // Assert
    assert_eq!(
        text,
        r"Device/DeviceInfo/SerialNumber: SER-1
Device/DeviceInfo/UpTime:       100
Device/NoSuchLeaf:              XMO_UNKNOWN_PATH_ERR"
    );
}

#[test]
fn test_human_view_system_accounts_plain_renders_lists() {
    // Arrange
    let value = json!([
        {"name": "admin", "write": ["WAN"], "read_only": ["LAN"]},
        {"name": "guest", "write": [], "read_only": ["LAN"]}
    ]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::SystemAccounts));

    // Assert
    assert_eq!(
        text,
        r"admin:
  write:     WAN
  read_only: LAN
guest:
  write:     (none)
  read_only: LAN"
    );
}

#[test]
fn test_human_view_system_logs_saved_plain_renders_line() {
    // Arrange
    let value = json!({"ok": true, "path": "/tmp/log.txt", "bytes": 33});

    // Act
    let text = render_human(&value, &view_plain(HumanView::SystemLogsSaved));

    // Assert
    assert_eq!(text, "saved 33 bytes to /tmp/log.txt");
}

#[test]
fn test_human_view_daemon_status_plain_renders_every_field() {
    // Arrange
    let value = json!({
        "uptime_secs": 1234,
        "last_check": {
            "at": "2026-12-05T12:00:00Z",
            "ok": true,
            "steps": {"link": "up", "modem": "ok", "wan": "up", "sites": "ok"}
        },
        "consecutive_failures": 0,
        "last_reboot": {"at": "2026-12-04T00:00:00Z", "reason": "threshold"},
        "reboots_last_24h": 1,
        "cooldown_remaining_secs": 0,
        "wan_state": "up",
        "version": "0.1.0"
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::DaemonStatus));

    // Assert
    assert_eq!(
        text,
        r"uptime: 20m 34s
version: 0.1.0
wan state: UP
last check:
  at:     2026-12-05T12:00:00Z
  result: ok
  steps:
    link:  up
    modem: ok
    wan:   up
    sites: ok
consecutive failures: 0
last reboot:          2026-12-04T00:00:00Z (threshold)
reboots last 24h:     1
cooldown:             0s"
    );
}

#[test]
fn test_human_view_daemon_status_color_marks_steps_ok_and_fail() {
    // Arrange
    let value = json!({
        "uptime_secs": 0, "version": "0.1.0", "wan_state": "down",
        "consecutive_failures": 2, "last_reboot": null,
        "reboots_last_24h": 0, "cooldown_remaining_secs": 0,
        "last_check": {"at": "2026-12-05T12:00:00Z", "ok": false,
                       "steps": {"link": "up", "modem": "failed",
                                 "wan": "down", "sites": "skipped"}}
    });

    // Act
    let text = render_human(&value, &view_colored(HumanView::DaemonStatus));

    // Assert
    assert!(text.contains("\x1b[92mup\x1b[0m"));
    assert!(text.contains("\x1b[91mfailed\x1b[0m"));
    assert!(text.contains("\x1b[93mskipped\x1b[0m"));
    assert!(text.contains("\x1b[93mDOWN\x1b[0m"));
}

#[test]
fn test_human_view_daemon_check_plain_renders_steps() {
    // Arrange
    let value = json!({"ok": false, "steps": {"link": "up", "modem": "failed",
                                              "wan": "down", "sites": "skipped"}});

    // Act
    let text = render_human(&value, &view_plain(HumanView::DaemonCheck));

    // Assert
    assert_eq!(
        text,
        r"ok: false
steps:
  link:  up
  modem: failed
  wan:   down
  sites: skipped"
    );
}

#[test]
fn test_human_view_daemon_config_plain_renders_nested_object() {
    // Arrange
    let value = json!({
        "schema_version": 1,
        "modem": {"host": "192.0.2.1", "password": "***"},
        "logging": {"filter": "info"}
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::DaemonConfig));

    // Assert
    assert_eq!(
        text,
        r"schema_version: 1
modem:
  host:     192.0.2.1
  password: ***
logging:
  filter: info"
    );
}

#[test]
fn test_human_view_daemon_reload_plain_renders_summary_and_restart_list() {
    // Arrange
    let value = json!({
        "config": {"schema_version": 1, "modem": {"host": "192.0.2.1"}},
        "restart_required": ["modem.host", "modem.user"]
    });
    let empty = json!({"config": {"schema_version": 1}, "restart_required": []});

    // Act
    let text = render_human(&value, &view_plain(HumanView::DaemonReload));
    let empty_text = render_human(&empty, &view_plain(HumanView::DaemonReload));

    // Assert
    assert_eq!(
        text,
        r"config:
  schema_version: 1
  modem:
    host: 192.0.2.1
restart required: modem.host, modem.user"
    );
    assert_eq!(
        empty_text,
        "config:\n  schema_version: 1\nrestart required: (none)"
    );
}

#[test]
fn test_human_view_daemon_reboot_and_stop_plain_render_status_lines() {
    // Arrange
    let reboot = json!({"accepted": true});
    let stop = json!({"stopping": true});

    // Act
    let reboot_text = render_human(&reboot, &view_plain(HumanView::DaemonReboot));
    let stop_text = render_human(&stop, &view_plain(HumanView::DaemonStop));

    // Assert
    assert_eq!(reboot_text, "reboot accepted");
    assert_eq!(stop_text, "daemon stopping");
}

#[test]
fn test_human_view_write_plain_renders_success_and_result() {
    // Arrange
    let ok = json!({"ok": true});
    let scalar = json!({"ok": true, "result": "done"});
    let object = json!({"ok": true, "result": {"a": 1}});
    let accepted = json!({"accepted": true});
    let stopping = json!({"stopping": true});

    // Act
    let ok_text = render_human(&ok, &view_plain(HumanView::Write));
    let scalar_text = render_human(&scalar, &view_plain(HumanView::Write));
    let object_text = render_human(&object, &view_plain(HumanView::Write));
    let accepted_text = render_human(&accepted, &view_plain(HumanView::Write));
    let stopping_text = render_human(&stopping, &view_plain(HumanView::Write));

    // Assert
    assert_eq!(ok_text, "ok");
    assert_eq!(scalar_text, "ok\nresult: done");
    assert_eq!(object_text, "ok\nresult:\n  a: 1");
    assert_eq!(accepted_text, "accepted");
    assert_eq!(stopping_text, "stopping");
}

#[test]
fn test_human_view_write_color_styles_ok_line() {
    // Arrange
    let value = json!({"ok": true});

    // Act
    let text = render_human(&value, &view_colored(HumanView::Write));

    // Assert
    assert_eq!(text, "\x1b[92mok\x1b[0m");
}

#[test]
fn test_human_view_dry_run_plain_renders_action_lines() {
    // Arrange
    let value = json!({
        "dry_run": true,
        "actions": [
            {"method": "setValue",
             "xpath": "Device/WiFi/SSIDs/SSID[Alias=\"WL_PRIV_5G\"]/Enable",
             "parameters": {"value": true}},
            {"method": "deleteChild", "xpath": "Device/NAT/PortMappings/PortMapping"},
            {"method": "ping", "xpath": "Device",
             "parameters": {"Host": "example.com", "Count": 4}}
        ]
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::DryRun));

    // Assert
    assert_eq!(
        text,
        r#"would send:
  setValue Device/WiFi/SSIDs/SSID[Alias="WL_PRIV_5G"]/Enable value=true
  deleteChild Device/NAT/PortMappings/PortMapping
  ping Device Host=example.com Count=4"#
    );
}

#[test]
fn test_human_view_dry_run_plain_renders_daemon_request() {
    // Arrange
    let value = json!({
        "dry_run": true,
        "request": {"method": "POST", "path": "/v1/reboot", "body": {"confirm": true}}
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::DryRun));

    // Assert
    assert_eq!(text, "would send:\n  POST /v1/reboot confirm=true");
}

#[test]
fn test_human_view_dry_run_color_styles_method_and_parameters() {
    // Arrange
    let value = json!({
        "dry_run": true,
        "actions": [{"method": "setValue", "xpath": "Device/X",
                     "parameters": {"value": true}}]
    });

    // Act
    let text = render_human(&value, &view_colored(HumanView::DryRun));

    // Assert
    assert_eq!(
        text,
        "\x1b[96mwould send:\x1b[0m\n  \x1b[96msetValue\x1b[0m Device/X \x1b[94mvalue\x1b[0m=\x1b[92mtrue\x1b[0m"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one test asserts the exact plain text of every config view"
)]
fn test_human_view_config_views_plain_render_exact_text() {
    // Arrange
    let list = json!({
        "modem.host": "192.0.2.1",
        "daemon.interval_secs": 60,
        "connection.verify_tls": true
    });
    let doctor = json!({
        "path": "/tmp/config.toml",
        "checks": [
            {"name": "config file", "problem": null},
            {"name": "required keys", "problem": "modem.host is empty"}
        ]
    });
    let init = json!({
        "path": "/tmp/config.toml",
        "hints": [
            "sagemcom config set modem.host <host>",
            "sagemcom config set modem.user <user>"
        ]
    });

    // Act
    let list_text = render_human(&list, &view_plain(HumanView::ConfigList));
    let scalar_text = render_human(&json!(60), &view_plain(HumanView::ConfigScalar));
    let path_text = render_human(
        &json!({"path": "/tmp/config.toml", "state": "present"}),
        &view_plain(HumanView::ConfigPath),
    );
    let init_text = render_human(&init, &view_plain(HumanView::ConfigInit));
    let set_text = render_human(
        &json!({"key": "modem.host", "value": "192.0.2.1"}),
        &view_plain(HumanView::ConfigSet),
    );
    let migrate = json!({
        "path": "/tmp/config.toml",
        "carried": ["modem.host"],
        "dropped": [],
        "added": ["output.color"],
        "password_empty": true
    });
    let migrate_text = render_human(&migrate, &view_plain(HumanView::ConfigMigrate));
    let doctor_text = render_human(&doctor, &view_plain(HumanView::ConfigDoctor));

    // Assert
    assert_eq!(
        list_text,
        "modem.host = 192.0.2.1\ndaemon.interval_secs = 60\nconnection.verify_tls = true"
    );
    assert_eq!(scalar_text, "60");
    assert_eq!(path_text, "/tmp/config.toml (present)");
    assert_eq!(
        init_text,
        r"wrote /tmp/config.toml
set the modem settings before the first run:
  sagemcom config set modem.host <host>
  sagemcom config set modem.user <user>"
    );
    assert_eq!(set_text, "modem.host = 192.0.2.1");
    assert_eq!(
        migrate_text,
        r"wrote /tmp/config.toml
carried: modem.host
dropped: (none)
added: output.color
modem.password is still empty; run `sagemcom config set modem.password --stdin`"
    );
    assert_eq!(
        doctor_text,
        r"config doctor: /tmp/config.toml
ok   config file
FAIL required keys: modem.host is empty"
    );
}

#[test]
fn test_human_view_config_doctor_color_styles_ok_and_fail_lines() {
    // Arrange
    let value = json!({
        "path": "/tmp/config.toml",
        "checks": [
            {"name": "config file", "problem": null},
            {"name": "required keys", "problem": "modem.host is empty"}
        ]
    });

    // Act
    let text = render_human(&value, &view_colored(HumanView::ConfigDoctor));

    // Assert
    assert_eq!(
        text,
        "\x1b[96mconfig doctor: /tmp/config.toml\x1b[0m\n\x1b[92mok   config file\x1b[0m\n\x1b[91mFAIL required keys: modem.host is empty\x1b[0m"
    );
}

#[test]
fn test_human_view_status_custom_palette_uses_configured_colors() {
    // Arrange
    let value = json!({
        "model": "M", "fw": "F", "serial": "S", "uptime_s": 0,
        "cpu_pct": 1, "mem_used_pct": 2.0, "temp_c": 3,
        "wan": {"status": "UP", "ipv4": "1", "gw": "2", "dns": "3", "ipv6_prefix": []},
        "fiber": {"status": "UP", "rx_dbm": -1.0, "tx_dbm": 1.0, "alarm": "NO_ALARM"},
        "wifi": [], "hosts_active": 0, "hosts_known": 0
    });
    let colors = ColorsConfig {
        heading: ColorName::Red,
        ok: ColorName::Magenta,
        ..Default::default()
    };

    // Act
    let text = render_human(&value, &view_colored_with(HumanView::Status, &colors));

    // Assert
    assert!(text.contains("\x1b[31mM\x1b[0m"));
    assert!(text.contains("\x1b[35mUP\x1b[0m"));
    assert_eq!(text.matches('\u{1b}').count() % 2, 0);
}

#[test]
fn test_human_format_helpers_cover_boundaries() {
    // Act
    let duration = human_duration(-5);
    let bytes = human_bytes(1_099_511_627_776);

    // Assert
    assert_eq!(duration, "0s");
    assert_eq!(bytes, "1.0 TiB");
}

#[test]
fn test_human_view_config_path_renders_absent_and_unknown_states() {
    // Arrange
    let absent = json!({"path": "/tmp/config.toml", "state": "absent"});
    let missing = json!({"path": "/tmp/config.toml"});

    // Act
    let absent_text = render_human(&absent, &view_plain(HumanView::ConfigPath));
    let missing_text = render_human(&missing, &view_plain(HumanView::ConfigPath));
    let colored = render_human(&absent, &view_colored(HumanView::ConfigPath));

    // Assert
    assert_eq!(absent_text, "/tmp/config.toml (absent)");
    assert_eq!(missing_text, "/tmp/config.toml (unknown)");
    assert!(colored.contains("\x1b[93mabsent\x1b[0m"));
}

#[test]
fn test_human_view_config_init_without_hints_renders_header_only() {
    // Arrange
    let value = json!({"path": "/tmp/config.toml"});

    // Act
    let text = render_human(&value, &view_plain(HumanView::ConfigInit));

    // Assert
    assert_eq!(
        text,
        "wrote /tmp/config.toml\nset the modem settings before the first run:"
    );
}

#[test]
fn test_human_view_config_migrate_without_password_hint_omits_line() {
    // Arrange
    let value = json!({
        "path": "/tmp/config.toml",
        "carried": ["modem.host"],
        "dropped": [],
        "added": [],
        "password_empty": false
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::ConfigMigrate));

    // Assert
    assert_eq!(
        text,
        "wrote /tmp/config.toml\ncarried: modem.host\ndropped: (none)\nadded: (none)"
    );
}

#[test]
fn test_human_view_config_list_non_object_falls_back_to_generic() {
    // Arrange
    let value = json!("scalar");

    // Act
    let text = render_human(&value, &view_plain(HumanView::ConfigList));

    // Assert
    assert_eq!(text, "scalar");
}

#[test]
fn test_human_view_write_false_and_array_result_render() {
    // Arrange
    let failed = json!({"ok": false});
    let array = json!({"ok": true, "result": [1, 2]});
    let fallback = json!({"unexpected": 1});

    // Act
    let failed_text = render_human(&failed, &view_plain(HumanView::Write));
    let array_text = render_human(&array, &view_plain(HumanView::Write));
    let fallback_text = render_human(&fallback, &view_plain(HumanView::Write));

    // Assert
    assert_eq!(failed_text, "failed");
    assert_eq!(array_text, "ok\nresult:\n  1, 2");
    assert_eq!(fallback_text, "unexpected: 1");
}

#[test]
fn test_human_view_dry_run_without_actions_renders_none() {
    // Arrange
    let empty_actions = json!({"dry_run": true, "actions": []});
    let empty_shape = json!({"dry_run": true});

    // Act
    let actions_text = render_human(&empty_actions, &view_plain(HumanView::DryRun));
    let shape_text = render_human(&empty_shape, &view_plain(HumanView::DryRun));

    // Assert
    assert_eq!(actions_text, "would send:\n  (none)");
    assert_eq!(shape_text, "would send:\n  (none)");
}

#[test]
fn test_human_view_dry_run_compact_nested_parameters_render_json() {
    // Arrange
    let value = json!({
        "dry_run": true,
        "actions": [{
            "method": "addChild",
            "xpath": "Device/X",
            "parameters": {"value": {"A": 1}}
        }]
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::DryRun));

    // Assert
    assert_eq!(text, "would send:\n  addChild Device/X value={\"A\":1}");
}

#[test]
fn test_human_view_get_multi_handles_empty_and_non_object() {
    // Arrange
    let empty = json!({});
    let scalar = json!(5);

    // Act
    let empty_text = render_human(&empty, &view_plain(HumanView::GetMulti));
    let scalar_text = render_human(&scalar, &view_plain(HumanView::GetMulti));

    // Assert
    assert_eq!(empty_text, "(none)");
    assert_eq!(scalar_text, "5");
}

#[test]
fn test_human_view_system_accounts_handles_empty_and_non_array() {
    // Arrange
    let empty = json!([]);
    let scalar = json!("x");

    // Act
    let empty_text = render_human(&empty, &view_plain(HumanView::SystemAccounts));
    let scalar_text = render_human(&scalar, &view_plain(HumanView::SystemAccounts));

    // Assert
    assert_eq!(empty_text, "(none)");
    assert_eq!(scalar_text, "x");
}

#[test]
fn test_human_view_describe_empty_array_renders_none() {
    // Arrange
    let value = json!([]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::Describe));

    // Assert
    assert_eq!(text, "(none)");
}

#[test]
fn test_human_view_tree_handles_scalar_empty_and_bare_list() {
    // Arrange
    let scalar = json!(5);
    let empty = json!({});
    let bare_list = json!({"_len": 0});

    // Act
    let scalar_text = render_human(&scalar, &view_plain(HumanView::Tree));
    let empty_text = render_human(&empty, &view_plain(HumanView::Tree));
    let list_text = render_human(&bare_list, &view_plain(HumanView::Tree));

    // Assert
    assert_eq!(scalar_text, "5");
    assert_eq!(empty_text, "(none)");
    assert_eq!(list_text, "[0 items]");
}

#[test]
fn test_human_view_daemon_reboot_and_stop_fallback_to_generic() {
    // Arrange
    let value = json!({"other": 1});

    // Act
    let reboot_text = render_human(&value, &view_plain(HumanView::DaemonReboot));
    let stop_text = render_human(&value, &view_plain(HumanView::DaemonStop));

    // Assert
    assert_eq!(reboot_text, "other: 1");
    assert_eq!(stop_text, "other: 1");
}

#[test]
fn test_human_view_daemon_status_without_check_or_reboot_renders_placeholders() {
    // Arrange
    let value = json!({
        "uptime_secs": 0,
        "version": "1.0.0",
        "wan_state": "unknown",
        "consecutive_failures": 0,
        "cooldown_remaining_secs": 0
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::DaemonStatus));

    // Assert
    assert!(text.contains("last check: (none)"));
    assert!(text.contains("last reboot:          never"));
}

#[test]
fn test_human_view_daemon_config_humanizes_byte_limit_and_containers() {
    // Arrange
    let value = json!({
        "logging": {"max_bytes": 10_485_760},
        "container": {"a": null, "b": {}, "c": [1, 2], "d": []}
    });

    // Act
    let text = render_human(&value, &view_plain(HumanView::DaemonConfig));

    // Assert
    assert!(text.contains("max_bytes: 10.0 MiB"));
    assert!(text.contains("b: (none)"));
    assert!(text.contains("c: 1, 2"));
    assert!(text.contains("d: (none)"));
}

#[test]
fn test_human_view_table_cell_kind_fallbacks_render_as_text() {
    // Arrange
    let value = json!([{
        "uid": 1, "name": "n", "ip": "i", "mac": "m",
        "active": "yes", "link": "l", "type": "t", "lease_s": "3600"
    }]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::Hosts));

    // Assert
    assert!(text.contains("yes"));
    assert!(text.contains("3600"));
}

#[test]
fn test_human_view_wifi_list_empty_array_renders_none() {
    // Arrange
    let value = json!([]);

    // Act
    let text = render_human(&value, &view_plain(HumanView::WifiList));

    // Assert
    assert_eq!(text, "(none)");
}

#[test]
fn test_human_view_config_init_and_migrate_color_use_roles() {
    // Arrange
    let init =
        json!({"path": "/tmp/config.toml", "hints": ["sagemcom config set modem.host <host>"]});
    let migrate = json!({
        "path": "/tmp/config.toml",
        "carried": ["modem.host"],
        "dropped": [],
        "added": [],
        "password_empty": true
    });

    // Act
    let init_text = render_human(&init, &view_colored(HumanView::ConfigInit));
    let migrate_text = render_human(&migrate, &view_colored(HumanView::ConfigMigrate));

    // Assert
    assert!(init_text.contains("\x1b[96mwrote\x1b[0m /tmp/config.toml"));
    assert!(init_text.contains("\x1b[96mset the modem settings before the first run:\x1b[0m"));
    assert!(init_text.contains("  \x1b[90msagemcom config set modem.host <host>\x1b[0m"));
    assert!(migrate_text.contains(
        "\x1b[93mmodem.password is still empty; run `sagemcom config set modem.password --stdin`\x1b[0m"
    ));
}

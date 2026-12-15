// SPDX-License-Identifier: MIT

//! Unit tests for the generic human renderer.

use sagemcom_config::{ColorName, ColorsConfig};
use serde_json::json;

use super::{HumanRender, HumanView, Palette, ansi_code, render_human};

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

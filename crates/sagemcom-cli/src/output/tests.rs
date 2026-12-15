// SPDX-License-Identifier: MIT

use std::borrow::Cow;

use sagemcom_config::{ColorName, ColorsConfig};
use serde_json::{Map, Value, json};

use super::{
    ErrorRender, OutputOptions, Where, emit, filter_rows, filter_rows_cow,
    human::{HumanRender, Palette},
    limit_rows, limit_rows_cow, parse_where, project_fields, project_fields_cow, redact,
    redact_cow, render, render_error, render_error_human, write_stderr, write_stdout,
};
use crate::cli::{CliError, Format};

/// Build an envelope without extra keys.
fn no_extras() -> Map<String, Value> {
    Map::new()
}

/// Build the default options for one format.
fn options(format: Format) -> OutputOptions {
    OutputOptions {
        format,
        fields: Vec::new(),
        where_: Vec::new(),
        limit: None,
        show_secrets: false,
        human: HumanRender::default(),
    }
}

#[test]
fn test_out_json_compact_returns_exact_bytes() {
    // Arrange
    let value = json!({"serial": "A1B2", "up": true, "count": 2});

    // Act
    let text = emit(&value, &options(Format::Json)).expect("the pipeline renders");

    // Assert — `emit` adds the one trailing newline (`output.py:118`).
    assert_eq!(
        text.as_bytes(),
        b"{\"serial\":\"A1B2\",\"up\":true,\"count\":2}\n"
    );
}

#[test]
fn test_out_json_non_ascii_is_utf8() {
    // Arrange
    let value = json!({"name": "café"});

    // Act
    let text = emit(&value, &options(Format::Json)).expect("the pipeline renders");

    // Assert
    assert_eq!(text.as_bytes(), b"{\"name\":\"caf\xc3\xa9\"}\n");
}

#[test]
fn test_out_json_preserves_insertion_order() {
    // Arrange
    let value = json!({"z": 1, "a": 2});

    // Act
    let text = emit(&value, &options(Format::Json)).expect("the pipeline renders");

    // Assert
    assert_eq!(text, "{\"z\":1,\"a\":2}\n");
}

#[test]
fn test_out_human_renders_aligned_rows() {
    // Arrange
    let value = json!({"serial": "A1B2", "up": true});

    // Act
    let text = emit(&value, &options(Format::Human)).expect("the pipeline renders");

    // Assert
    assert_eq!(text, "serial: A1B2\nup:     true\n");
}

#[test]
fn test_out_human_uses_options_color_and_palette() {
    // Arrange
    let value = json!({"n": 1});
    let mut settings = options(Format::Human);
    settings.human = HumanRender {
        color: true,
        ..HumanRender::default()
    };

    // Act
    let text = emit(&value, &settings).expect("the pipeline renders");

    // Assert
    assert_eq!(text, "\x1b[94mn\x1b[0m: \x1b[93m1\x1b[0m\n");
}

#[test]
fn test_out_render_human_without_options_is_plain() {
    // Arrange
    let value = json!({"a": 1});

    // Act
    let text = render(&value, Format::Human);

    // Assert
    assert_eq!(text, Ok("a: 1".to_owned()));
}

#[test]
fn test_out_error_json_returns_exact_bytes() {
    // Arrange
    let extras = no_extras();

    // Act
    let text = render_error("authentication", "bad password", &extras);

    // Assert
    assert_eq!(
        text.as_bytes(),
        b"{\"error\":{\"type\":\"authentication\",\"message\":\"bad password\"}}\n"
    );
}

#[test]
fn test_out_error_escapes_non_ascii() {
    // Arrange
    let extras = no_extras();

    // Act
    let text = render_error("unknown", "café", &extras);

    // Assert
    assert_eq!(
        text.as_bytes(),
        b"{\"error\":{\"type\":\"unknown\",\"message\":\"caf\\u00e9\"}}\n"
    );
    assert!(text.is_ascii());
}

#[test]
fn test_out_error_escapes_astral_character_as_surrogate_pair() {
    // Arrange
    let extras = no_extras();

    // Act
    let text = render_error("unknown", "😀", &extras);

    // Assert
    assert_eq!(
        text.as_bytes(),
        b"{\"error\":{\"type\":\"unknown\",\"message\":\"\\ud83d\\ude00\"}}\n"
    );
    assert!(text.is_ascii());
}

#[test]
fn test_out_error_appends_extras_after_message() {
    // Arrange
    let mut extras = Map::new();
    extras.insert("code".to_owned(), json!(16_777_236));
    extras.insert("xpath".to_owned(), json!("Device"));

    // Act
    let text = render_error("router", "m", &extras);

    // Assert
    assert_eq!(
        text,
        "{\"error\":{\"type\":\"router\",\"message\":\"m\",\"code\":16777236,\"xpath\":\"Device\"}}\n"
    );
}

#[test]
fn test_confirmation_envelope_has_actions() {
    // Arrange
    let message = "this action is destructive; re-run with --yes (or --dry-run to preview)";
    let mut extras = Map::new();
    extras.insert(
        "actions".to_owned(),
        json!([{"method": "deleteChild", "xpath": "Device.WiFi"}]),
    );

    // Act
    let text = render_error("confirmation_required", message, &extras);

    // Assert
    assert_eq!(
        text.as_bytes(),
        b"{\"error\":{\"type\":\"confirmation_required\",\"message\":\"this action is destructive; re-run with --yes (or --dry-run to preview)\",\"actions\":[{\"method\":\"deleteChild\",\"xpath\":\"Device.WiFi\"}]}}\n"
    );
}

#[test]
fn test_out_error_escapes_newline_in_message() {
    // Arrange
    let extras = no_extras();

    // Act
    let text = render_error("usage", "a\nb", &extras);

    // Assert
    assert_eq!(
        text.as_bytes(),
        b"{\"error\":{\"type\":\"usage\",\"message\":\"a\\nb\"}}\n"
    );
    assert_eq!(text.lines().count(), 1);
}

#[test]
fn test_out_write_stdout_writes_exact_bytes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut writer = Vec::new();

    // Act
    write_stdout(&mut writer, "café\n")?;

    // Assert
    assert_eq!(writer, b"caf\xc3\xa9\n");
    Ok(())
}

#[test]
fn test_out_write_stderr_writes_exact_bytes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut writer = Vec::new();
    let text = render_error("unknown", "café", &no_extras());

    // Act
    write_stderr(&mut writer, &text)?;

    // Assert
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"unknown\",\"message\":\"caf\\u00e9\"}}\n"
    );
    Ok(())
}

/// Parse one list of valid filter expressions.
fn where_from(expressions: &[&str]) -> Vec<Where> {
    let owned: Vec<String> = expressions
        .iter()
        .map(|expression| (*expression).to_owned())
        .collect();
    parse_where(&owned).unwrap_or_default()
}

/// Parse one expression that a test expects to reject.
fn parse_one(expression: &str) -> Result<Vec<Where>, CliError> {
    parse_where(&[expression.to_owned()])
}

#[test]
fn test_output_pipeline_order() {
    // Arrange: redaction must precede the filter, the filter must precede the
    // limit, and the limit must precede projection.
    let value = json!([
        {"Name": "c", "Password": ""},
        {"Name": "a", "Password": "hunter2"},
        {"Name": "b", "Password": "x"}
    ]);
    let mut settings = options(Format::Json);
    settings.fields = vec!["Name".to_owned()];
    settings.where_ = where_from(&["Password=***"]);
    settings.limit = Some(1);

    // Act
    let result = emit(&value, &settings);

    // Assert
    assert_eq!(result, Ok("[{\"Name\":\"a\"}]\n".to_owned()));
}

#[test]
fn test_out_pretty() {
    // Arrange
    let value = json!({"serial": "A1B2", "up": true});

    // Act
    let result = emit(&value, &options(Format::Pretty));

    // Assert
    assert_eq!(
        result,
        Ok("{\n  \"serial\": \"A1B2\",\n  \"up\": true\n}\n".to_owned())
    );
}

#[test]
fn test_out_jsonl() {
    // Arrange
    let value = json!([{"a": 1}, {"b": 2}]);

    // Act
    let result = emit(&value, &options(Format::Jsonl));

    // Assert
    assert_eq!(result, Ok("{\"a\":1}\n{\"b\":2}\n".to_owned()));
}

#[test]
fn test_out_jsonl_non_list_is_one_row() {
    // Arrange
    let value = json!({"a": 1});

    // Act
    let result = emit(&value, &options(Format::Jsonl));

    // Assert
    assert_eq!(result, Ok("{\"a\":1}\n".to_owned()));
}

#[test]
fn test_out_tsv() {
    // Arrange: the header is the union of the keys in first-seen order.
    let value = json!([{"a": 1, "b": "x"}, {"b": "y", "c": true}]);

    // Act
    let result = emit(&value, &options(Format::Tsv));

    // Assert
    assert_eq!(result, Ok("a\tb\tc\n1\tx\t\n\ty\ttrue\n".to_owned()));
}

#[test]
fn test_out_tsv_dict_is_key_value_lines() {
    // Arrange
    let value = json!({"a": {"b": 1}, "c": [1, 2], "d": null});

    // Act
    let result = emit(&value, &options(Format::Tsv));

    // Assert
    assert_eq!(result, Ok("a\t{\"b\":1}\nc\t[1,2]\nd\t\n".to_owned()));
}

#[test]
fn test_out_tsv_scalar_list_is_lines() {
    // Arrange
    let value = json!([true, false, 1]);

    // Act
    let result = emit(&value, &options(Format::Tsv));

    // Assert
    assert_eq!(result, Ok("true\nfalse\n1\n".to_owned()));
}

#[test]
fn test_out_tsv_scalar_is_cell() {
    // Arrange
    let value = json!("café");

    // Act
    let result = emit(&value, &options(Format::Tsv));

    // Assert
    assert_eq!(result, Ok("café\n".to_owned()));
}

#[test]
fn test_out_tsv_cell_replaces_tab_and_newline() {
    // Arrange
    let value = json!({"a": "x\ty\nz"});

    // Act
    let result = emit(&value, &options(Format::Tsv));

    // Assert
    assert_eq!(result, Ok("a\tx y z\n".to_owned()));
}

#[test]
fn test_out_tsv_mixed_list_uses_cells() {
    // Arrange
    let value = json!([{"a": 1}, 2]);

    // Act
    let result = emit(&value, &options(Format::Tsv));

    // Assert
    assert_eq!(result, Ok("{\"a\":1}\n2\n".to_owned()));
}

#[test]
fn test_out_tsv_empty_list_is_empty() {
    // Arrange
    let value = json!([]);

    // Act
    let result = emit(&value, &options(Format::Tsv));

    // Assert
    assert_eq!(result, Ok(String::new()));
}

#[test]
fn test_out_raw() {
    // Arrange
    let value = json!("hello");

    // Act
    let result = emit(&value, &options(Format::Raw));

    // Assert
    assert_eq!(result, Ok("hello\n".to_owned()));
}

#[test]
fn test_out_raw_string_keeps_tab_and_newline() {
    // Arrange
    let value = json!("a\tb\nc");

    // Act
    let result = emit(&value, &options(Format::Raw));

    // Assert
    assert_eq!(result, Ok("a\tb\nc\n".to_owned()));
}

#[test]
fn test_out_raw_number_uses_cell() {
    // Arrange
    let value = json!(5);

    // Act
    let result = emit(&value, &options(Format::Raw));

    // Assert
    assert_eq!(result, Ok("5\n".to_owned()));
}

#[test]
fn test_redact_key_suffix() {
    // Arrange: each suffix matches case-insensitively at the end of the key.
    let value = json!({
        "Password": "p1",
        "userPassphrase": "p2",
        "clientSecret": "s",
        "WPA_PresharedKey": "k",
        "WepKey": "w",
        "PIN": "1234",
        "accessToken": "t",
        "Name": "kept",
        "passwords": "kept"
    });

    // Act
    let result = redact(&value);

    // Assert
    assert_eq!(
        result,
        json!({
            "Password": "***",
            "userPassphrase": "***",
            "clientSecret": "***",
            "WPA_PresharedKey": "***",
            "WepKey": "***",
            "PIN": "***",
            "accessToken": "***",
            "Name": "kept",
            "passwords": "kept"
        })
    );
}

#[test]
fn test_redact_sentinels() {
    // Arrange
    let value = json!({
        "Password": "",
        "Token": "_XMO_WRITE_ONLY_",
        "Secret": "_XMO_UNDEFINED_WRITE_ONLY_",
        "Passphrase": "x"
    });

    // Act
    let result = redact(&value);

    // Assert
    assert_eq!(
        result,
        json!({
            "Password": "",
            "Token": "_XMO_WRITE_ONLY_",
            "Secret": "_XMO_UNDEFINED_WRITE_ONLY_",
            "Passphrase": "***"
        })
    );
}

#[test]
fn test_redact_strings_only() {
    // Arrange: a non-string value is recursed, never replaced.
    let value = json!({
        "Password": 123,
        "Token": true,
        "Secret": null,
        "Pin": ["plain"],
        "Passphrase": {"Token": "nested"}
    });

    // Act
    let result = redact(&value);

    // Assert
    assert_eq!(
        result,
        json!({
            "Password": 123,
            "Token": true,
            "Secret": null,
            "Pin": ["plain"],
            "Passphrase": {"Token": "***"}
        })
    );
}

#[test]
fn test_show_secrets_bypasses_redaction_only() {
    // Arrange: the filter, limit and projection still apply.
    let value = json!([
        {"Name": "a", "Password": "hunter2"},
        {"Name": "b", "Password": "x"}
    ]);
    let mut settings = options(Format::Json);
    settings.fields = vec!["Name".to_owned(), "Password".to_owned()];
    settings.where_ = where_from(&["Name=a"]);
    settings.limit = Some(1);
    settings.show_secrets = true;

    // Act
    let result = emit(&value, &settings);

    // Assert
    assert_eq!(
        result,
        Ok("[{\"Name\":\"a\",\"Password\":\"hunter2\"}]\n".to_owned())
    );
}

#[test]
fn test_where_filter() {
    // Arrange: every operator matches the first row only.
    let value = json!([
        {"Name": "Alpha", "Count": 5},
        {"Name": "beta", "Count": 1}
    ]);
    let conditions = where_from(&[
        "Name=alpha",
        "Name!=beta",
        "Name~lph",
        "Count>4",
        "Count<10",
    ]);

    // Act
    let result = filter_rows(&value, &conditions);

    // Assert
    assert_eq!(result, json!([{"Name": "Alpha", "Count": 5}]));
}

#[test]
fn test_where_filter_eq_mismatch_returns_no_rows() {
    // Arrange
    let value = json!([{"Name": "Alpha"}]);
    let conditions = where_from(&["Name=beta"]);

    // Act
    let result = filter_rows(&value, &conditions);

    // Assert
    assert_eq!(result, json!([]));
}

#[test]
fn test_where_filter_not_eq_match_returns_no_rows() {
    // Arrange
    let value = json!([{"Name": "Alpha"}]);
    let conditions = where_from(&["Name!=alpha"]);

    // Act
    let result = filter_rows(&value, &conditions);

    // Assert
    assert_eq!(result, json!([]));
}

#[test]
fn test_where_filter_contains_mismatch_returns_no_rows() {
    // Arrange
    let value = json!([{"Name": "Alpha"}]);
    let conditions = where_from(&["Name~zzz"]);

    // Act
    let result = filter_rows(&value, &conditions);

    // Assert
    assert_eq!(result, json!([]));
}

#[test]
fn test_where_filter_greater_than_mismatch_returns_no_rows() {
    // Arrange
    let value = json!([{"Count": 5}]);
    let conditions = where_from(&["Count>9"]);

    // Act
    let result = filter_rows(&value, &conditions);

    // Assert
    assert_eq!(result, json!([]));
}

#[test]
fn test_where_filter_less_than_mismatch_returns_no_rows() {
    // Arrange
    let value = json!([{"Count": 5}]);
    let conditions = where_from(&["Count<2"]);

    // Act
    let result = filter_rows(&value, &conditions);

    // Assert
    assert_eq!(result, json!([]));
}

#[test]
fn test_where_filter_non_numeric_returns_no_rows() {
    // Arrange
    let value = json!([{"Count": "many"}]);
    let conditions = where_from(&["Count>3"]);

    // Act
    let result = filter_rows(&value, &conditions);

    // Assert
    assert_eq!(result, json!([]));
}

#[test]
fn test_where_filter_non_numeric_bound_returns_no_rows() {
    // Arrange
    let value = json!([{"Count": 5}]);
    let conditions = where_from(&["Count<lots"]);

    // Act
    let result = filter_rows(&value, &conditions);

    // Assert
    assert_eq!(result, json!([]));
}

#[test]
fn test_where_filter_numeric_on_null_returns_no_rows() {
    // Arrange
    let value = json!([{"Count": null}]);
    let conditions = where_from(&["Count>1"]);

    // Act
    let result = filter_rows(&value, &conditions);

    // Assert
    assert_eq!(result, json!([]));
}

#[test]
fn test_where_filter_numeric_string_compares() {
    // Arrange
    let value = json!([{"Count": "5"}]);
    let conditions = where_from(&["Count>4"]);

    // Act
    let result = filter_rows(&value, &conditions);

    // Assert
    assert_eq!(result, json!([{"Count": "5"}]));
}

#[test]
fn test_where_filter_bool_and_null_stringified() {
    // Arrange
    let value = json!([
        {"Active": true, "Alias": null},
        {"Active": false, "Alias": "x"}
    ]);
    let conditions = where_from(&["Active=true", "Alias=null"]);

    // Act
    let result = filter_rows(&value, &conditions);

    // Assert
    assert_eq!(result, json!([{"Active": true, "Alias": null}]));
}

#[test]
fn test_where_empty_keeps_rows() {
    // Arrange
    let value = json!([1, 2]);

    // Act
    let result = filter_rows(&value, &[]);

    // Assert
    assert_eq!(result, json!([1, 2]));
}

#[test]
fn test_where_non_list_keeps_value() {
    // Arrange
    let value = json!({"a": 1});

    // Act
    let result = filter_rows(&value, &where_from(&["a=1"]));

    // Assert
    assert_eq!(result, json!({"a": 1}));
}

#[test]
fn test_where_bad_expression_is_usage() {
    // Arrange
    let expressions = ["no-operator", "=value", "na me=x", "key!value"];

    // Act
    let results = expressions.map(parse_one);

    // Assert
    assert_eq!(
        results.map(|result| result
            .err()
            .map(|error| matches!(error, CliError::Usage(_)))),
        [Some(true), Some(true), Some(true), Some(true)]
    );
}

#[test]
fn test_limit_rows() {
    // Arrange
    let value = json!([1, 2, 3]);

    // Act
    let result = limit_rows(&value, Some(2));

    // Assert
    assert_eq!(result, json!([1, 2]));
}

#[test]
fn test_limit_zero_returns_empty() {
    // Arrange
    let value = json!([1, 2, 3]);

    // Act
    let result = limit_rows(&value, Some(0));

    // Assert
    assert_eq!(result, json!([]));
}

#[test]
fn test_limit_non_list_keeps_value() {
    // Arrange
    let value = json!({"a": 1});

    // Act
    let result = limit_rows(&value, Some(1));

    // Assert
    assert_eq!(result, json!({"a": 1}));
}

#[test]
fn test_project_fields() {
    // Arrange: dotted paths reach nested objects and list indexes, including
    // a negative index.
    let value = json!({
        "Device": {
            "Name": "r",
            "SSIDs": [{"SSID": "a"}, {"SSID": "b"}]
        }
    });
    let fields = vec![
        "Device.Name".to_owned(),
        "Device.SSIDs.1.SSID".to_owned(),
        "Device.SSIDs.-1.SSID".to_owned(),
    ];

    // Act
    let result = project_fields(&value, &fields);

    // Assert
    assert_eq!(
        result,
        json!({
            "Device.Name": "r",
            "Device.SSIDs.1.SSID": "b",
            "Device.SSIDs.-1.SSID": "b"
        })
    );
}

#[test]
fn test_project_list_maps_each_row() {
    // Arrange
    let value = json!([{"a": 1}, {"b": 2}]);
    let fields = vec!["a".to_owned()];

    // Act
    let result = project_fields(&value, &fields);

    // Assert
    assert_eq!(result, json!([{"a": 1}, {"a": null}]));
}

#[test]
fn test_project_missing_is_null() {
    // Arrange
    let value = json!({
        "Device": {"Name": "r", "SSIDs": [{"SSID": "a"}]}
    });
    let fields = vec![
        "Missing".to_owned(),
        "Device.SSIDs.9.SSID".to_owned(),
        "Device.SSIDs.-9.SSID".to_owned(),
        "Device.SSIDs.name".to_owned(),
        "Device.SSIDs..SSID".to_owned(),
        "Device.Name.extra".to_owned(),
        "Device.SSIDs.99999999999999999999.SSID".to_owned(),
    ];

    // Act
    let result = project_fields(&value, &fields);

    // Assert
    assert_eq!(
        result,
        json!({
            "Missing": null,
            "Device.SSIDs.9.SSID": null,
            "Device.SSIDs.-9.SSID": null,
            "Device.SSIDs.name": null,
            "Device.SSIDs..SSID": null,
            "Device.Name.extra": null,
            "Device.SSIDs.99999999999999999999.SSID": null
        })
    );
}

#[test]
fn test_project_empty_fields_keeps_value() {
    // Arrange
    let value = json!({"a": 1});

    // Act
    let result = project_fields(&value, &[]);

    // Assert
    assert_eq!(result, json!({"a": 1}));
}

#[test]
fn test_project_non_object_keeps_scalar() {
    // Arrange
    let value = json!("x");

    // Act
    let result = project_fields(&value, &["a".to_owned()]);

    // Assert
    assert_eq!(result, json!("x"));
}

#[test]
fn test_empty_render_writes_nothing() {
    // Arrange
    let value = json!([]);

    // Act
    let result = emit(&value, &options(Format::Jsonl));

    // Assert
    assert_eq!(result, Ok(String::new()));
}

#[test]
fn test_empty_render_raw_empty_string_writes_nothing() {
    // Arrange
    let value = json!("");

    // Act
    let result = emit(&value, &options(Format::Raw));

    // Assert
    assert_eq!(result, Ok(String::new()));
}

#[test]
fn test_out_non_ascii_utf8() {
    // Arrange
    let value = json!("café");

    // Act
    let text = emit(&value, &options(Format::Raw)).unwrap_or_default();

    // Assert
    assert_eq!(text.as_bytes(), b"caf\xc3\xa9\n");
}

#[test]
fn test_out_float_corpus_is_semantic() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: the RT04 named corpus F1-F4 plus the supplementary S1 value.
    let value = json!({
        "f1": 1e20,
        "f2": 1.0,
        "f3": -0.0,
        "f4": 0.123_456_789_012_345_68_f64,
        "s1": 1e-7
    });

    // Act
    let text = emit(&value, &options(Format::Json))?;
    let parsed: Value = serde_json::from_str(&text)?;

    // Assert: the tier is semantic. The parsed value round-trips, and `1e-7`
    // keeps the `serde_json` spelling (`1e-7`); Python spells it `1e-07`, and
    // this test makes no Python-byte claim.
    assert_eq!(parsed, value);
    assert_eq!(
        text.as_bytes(),
        b"{\"f1\":1e+20,\"f2\":1.0,\"f3\":-0.0,\"f4\":0.12345678901234568,\"s1\":1e-7}\n"
    );
    Ok(())
}

#[test]
fn test_redact_cow_clean_value_borrows() {
    // Arrange — no key ends with a secret suffix.
    let value = json!({"Name": "router", "Hosts": [{"IPAddress": "192.0.2.1"}]});

    // Act
    let result = redact_cow(&value);

    // Assert — the common path keeps the caller's value.
    assert!(matches!(result, Cow::Borrowed(_)));
}

#[test]
fn test_redact_cow_secret_value_owns() {
    // Arrange — a nested secret forces a redacted copy.
    let value = json!({"Networks": [{"Password": "hunter22"}]});

    // Act
    let result = redact_cow(&value);

    // Assert
    assert_eq!(
        result.into_owned(),
        json!({"Networks": [{"Password": "***"}]})
    );
}

#[test]
fn test_redact_cow_scalar_borrows() {
    // Arrange — a scalar holds no key to redact.
    let value = json!("router");

    // Act
    let result = redact_cow(&value);

    // Assert
    assert!(matches!(result, Cow::Borrowed(_)));
}

#[test]
fn test_filter_rows_cow_without_conditions_borrows() {
    // Arrange
    let value = json!([{"name": "a"}]);

    // Act
    let result = filter_rows_cow(&value, &[]);

    // Assert
    assert!(matches!(result, Cow::Borrowed(_)));
}

#[test]
fn test_filter_rows_cow_with_conditions_owns() {
    // Arrange
    let value = json!([{"name": "a"}, {"name": "b"}]);

    // Act
    let result = filter_rows_cow(&value, &where_from(&["name=a"]));

    // Assert
    assert_eq!(result.into_owned(), json!([{"name": "a"}]));
}

#[test]
fn test_filter_rows_cow_non_list_borrows() {
    // Arrange — a filter on a single object keeps it unchanged.
    let value = json!({"name": "a"});

    // Act
    let result = filter_rows_cow(&value, &where_from(&["name=a"]));

    // Assert
    assert!(matches!(result, Cow::Borrowed(_)));
}

#[test]
fn test_limit_rows_cow_without_limit_borrows() {
    // Arrange
    let value = json!([1, 2, 3]);

    // Act
    let result = limit_rows_cow(&value, None);

    // Assert
    assert!(matches!(result, Cow::Borrowed(_)));
}

#[test]
fn test_limit_rows_cow_with_limit_owns() {
    // Arrange
    let value = json!([1, 2, 3]);

    // Act
    let result = limit_rows_cow(&value, Some(2));

    // Assert
    assert_eq!(result.into_owned(), json!([1, 2]));
}

#[test]
fn test_limit_rows_cow_non_list_with_limit_borrows() {
    // Arrange — a limit applies to a list only.
    let value = json!({"name": "a"});

    // Act
    let result = limit_rows_cow(&value, Some(1));

    // Assert
    assert!(matches!(result, Cow::Borrowed(_)));
}

#[test]
fn test_project_fields_cow_without_fields_borrows() {
    // Arrange
    let value = json!({"name": "a", "ip": "192.0.2.1"});

    // Act
    let result = project_fields_cow(&value, &[]);

    // Assert
    assert!(matches!(result, Cow::Borrowed(_)));
}

#[test]
fn test_project_fields_cow_with_fields_owns() {
    // Arrange
    let value = json!({"name": "a", "ip": "192.0.2.1"});

    // Act
    let result = project_fields_cow(&value, &["name".to_owned()]);

    // Assert
    assert_eq!(result.into_owned(), json!({"name": "a"}));
}

/// Build one human error render with the default palette and color off.
fn human_error(extras: Map<String, Value>) -> ErrorRender {
    ErrorRender {
        extras,
        color: false,
        palette: Palette::default(),
    }
}

#[test]
fn test_out_error_human_without_extras_renders_one_line() {
    // Arrange
    let options = ErrorRender::default();

    // Act
    let text = render_error_human("usage", "bad flag", &options);

    // Assert
    assert_eq!(text, "error: bad flag\n");
}

#[test]
fn test_out_error_human_with_color_styles_error_label() {
    // Arrange
    let options = ErrorRender {
        color: true,
        ..ErrorRender::default()
    };

    // Act
    let text = render_error_human("usage", "bad flag", &options);

    // Assert — the default configured error color is bright red (91).
    assert_eq!(text, "\x1b[91merror:\x1b[0m bad flag\n");
}

#[test]
fn test_out_error_human_scalar_extras_keep_insertion_order() {
    // Arrange
    let mut extras = Map::new();
    extras.insert("code".to_owned(), json!(16_777_236));
    extras.insert("xpath".to_owned(), json!("Device"));
    let options = human_error(extras);

    // Act
    let text = render_error_human("router", "m", &options);

    // Assert
    assert_eq!(text, "error: m\n  code: 16777236\n  xpath: Device\n");
}

#[test]
fn test_out_error_human_color_on_styles_extra_keys() {
    // Arrange
    let mut extras = Map::new();
    extras.insert("code".to_owned(), json!(16_777_236));
    extras.insert("xpath".to_owned(), json!("Device"));
    let options = ErrorRender {
        extras,
        color: true,
        palette: Palette::default(),
    };

    // Act
    let text = render_error_human("router", "m", &options);

    // Assert — the default configured key color is bright blue (94).
    assert_eq!(
        text,
        "\x1b[91merror:\x1b[0m m\n  \x1b[94mcode\x1b[0m: 16777236\n  \x1b[94mxpath\x1b[0m: Device\n"
    );
}

#[test]
fn test_out_error_human_custom_palette_changes_error_and_key_ansi() {
    // Arrange
    let mut extras = Map::new();
    extras.insert("field".to_owned(), json!("daemon.interval_secs"));
    let colors = ColorsConfig {
        error: ColorName::Green,
        key: ColorName::Cyan,
        ..Default::default()
    };
    let options = ErrorRender {
        extras,
        color: true,
        palette: Palette::from_config(&colors),
    };

    // Act
    let text = render_error_human("validation", "m", &options);

    // Assert
    assert_eq!(
        text,
        "\x1b[32merror:\x1b[0m m\n  \x1b[36mfield\x1b[0m: daemon.interval_secs\n"
    );
}

#[test]
fn test_out_error_human_actions_render_as_indented_table() {
    // Arrange
    let mut extras = Map::new();
    extras.insert(
        "actions".to_owned(),
        json!([{"method": "deleteChild", "xpath": "Device.WiFi"}]),
    );
    let options = human_error(extras);

    // Act
    let text = render_error_human(
        "confirmation_required",
        "this action is destructive; re-run with --yes",
        &options,
    );

    // Assert
    assert_eq!(
        text,
        concat!(
            "error: this action is destructive; re-run with --yes\n",
            "  actions:\n",
            "    method       xpath\n",
            "    deleteChild  Device.WiFi\n"
        )
    );
}

#[test]
fn test_out_error_human_actions_color_on_styles_key_and_table_heading() {
    // Arrange
    let mut extras = Map::new();
    extras.insert(
        "actions".to_owned(),
        json!([{"method": "deleteChild", "xpath": "Device.WiFi"}]),
    );
    let colors = ColorsConfig {
        heading: ColorName::Red,
        error: ColorName::Green,
        key: ColorName::Cyan,
        ..Default::default()
    };
    let options = ErrorRender {
        extras,
        color: true,
        palette: Palette::from_config(&colors),
    };

    // Act
    let text = render_error_human("confirmation_required", "m", &options);

    // Assert
    assert_eq!(
        text,
        concat!(
            "\x1b[32merror:\x1b[0m m\n",
            "  \x1b[36mactions\x1b[0m:\n",
            "    \x1b[31mmethod\x1b[0m       \x1b[31mxpath\x1b[0m\n",
            "    deleteChild  Device.WiFi\n"
        )
    );
}

#[test]
fn test_out_error_human_empty_container_renders_indented_none() {
    // Arrange
    let mut extras = Map::new();
    extras.insert("actions".to_owned(), json!([]));
    let options = human_error(extras);

    // Act
    let text = render_error_human("confirmation_required", "m", &options);

    // Assert
    assert_eq!(text, "error: m\n  actions:\n    (none)\n");
}

#[test]
fn test_out_error_human_color_off_emits_no_ansi() {
    // Arrange
    let mut extras = Map::new();
    extras.insert("actions".to_owned(), json!([{"method": "setValue"}]));
    extras.insert("field".to_owned(), json!("x"));
    let colors = ColorsConfig {
        error: ColorName::Red,
        ..Default::default()
    };
    let options = ErrorRender {
        extras,
        color: false,
        palette: Palette::from_config(&colors),
    };

    // Act
    let text = render_error_human("usage", "m", &options);

    // Assert
    assert!(!text.contains('\u{1b}'));
}

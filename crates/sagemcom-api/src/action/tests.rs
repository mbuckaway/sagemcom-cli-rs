// SPDX-License-Identifier: MIT

use std::path::Path;

use serde_json::{Value, json};

use super::{
    Action, Envelope, EnvelopeBody, WireAction, WireError, check_reply, error_outcome,
    parse_outcome,
};
use crate::errors::ApiError;
use crate::session::Session;

const LOGIN_ACTION_JSON: &str = r#"{"id":0,"method":"logIn","parameters":{"user":"admin","persistent":true,"session-options":{"nss":[{"name":"gtw","uri":"http://sagemcom.com/gateway-data"}],"language":"ident","context-flags":{"get-content-name":true,"local-time":true},"capability-depth":2,"capability-flags":{"name":true,"default-value":false,"restriction":true,"description":false},"time-format":"ISO_8601","write-only-string":"_XMO_WRITE_ONLY_","undefined-write-only-string":"_XMO_UNDEFINED_WRITE_ONLY_"}}}"#;

const AUTH_KEY: &str = "test-auth-key";

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/python-sagemcom-api")
        .join(name);
    let text = std::fs::read_to_string(&path).expect("fixture is readable");
    serde_json::from_str(&text).expect("fixture is JSON")
}

fn action_error_reply(description: &str) -> Value {
    json!({
        "reply": {
            "error": {"description": "XMO_REQUEST_ACTION_ERR"},
            "actions": [{"error": {"description": description}}],
        }
    })
}

#[test]
fn invalid_session_reset() {
    // Arrange
    let mut session = Session::default();
    session.store_login(12_345, "abcdef1234567890");
    let _ = session.next_request_id(false);
    let reply = json!({
        "reply": {
            "error": {"description": "XMO_INVALID_SESSION_ERR"},
            "actions": [],
        }
    });

    // Act
    let result = check_reply(&reply, &mut session, false);

    // Assert
    assert_eq!(
        result,
        Err(ApiError::InvalidSession(
            "XMO_INVALID_SESSION_ERR".to_owned()
        ))
    );
    assert_eq!(session.id(), 0);
    assert_eq!(session.nonce(), "");
    assert_eq!(session.request_id(), -1);
}

#[test]
fn action_error_map_golden() {
    // Arrange — one synthetic reply per action-level description, then the fallback
    let descriptions = [
        "XMO_NON_WRITABLE_PARAMETER_ERR",
        "XMO_INVALID_PATH_ERR",
        "XMO_UNKNOWN_PATH_ERR",
        "XMO_SOMETHING_ELSE",
    ];
    let mut session = Session::default();

    // Act
    let mapped: Vec<ApiError> = descriptions
        .iter()
        .map(|description| {
            check_reply(&action_error_reply(description), &mut session, false)
                .expect_err("the action error is raised")
        })
        .collect();

    // Assert
    assert_eq!(
        mapped,
        vec![
            ApiError::NonWritableParameter("XMO_NON_WRITABLE_PARAMETER_ERR".to_owned()),
            ApiError::UnknownPath("XMO_INVALID_PATH_ERR".to_owned()),
            ApiError::UnknownPath("XMO_UNKNOWN_PATH_ERR".to_owned()),
            ApiError::Unknown("XMO_SOMETHING_ELSE".to_owned()),
        ]
    );
}

#[test]
fn ignore_unknown_paths_only() {
    // Arrange — the fixture holds one success action and one unknown-path action
    let reply = fixture("xpaths_mixed_errors.json");
    let mut ignoring = Session::default();
    let mut strict = Session::default();

    // Act
    let suppressed = check_reply(&reply, &mut ignoring, true);
    let raised = check_reply(&reply, &mut strict, false);

    // Assert
    assert_eq!(suppressed, Ok(()));
    assert_eq!(
        raised,
        Err(ApiError::UnknownPath("XMO_UNKNOWN_PATH_ERR".to_owned()))
    );
}

#[test]
fn invalid_path_suppressed_only_when_ignoring() {
    // Arrange — one synthetic action-level `XMO_INVALID_PATH_ERR`
    let reply = action_error_reply("XMO_INVALID_PATH_ERR");
    let mut ignoring = Session::default();
    let mut strict = Session::default();

    // Act
    let suppressed = check_reply(&reply, &mut ignoring, true);
    let raised = check_reply(&reply, &mut strict, false);

    // Assert
    assert_eq!(suppressed, Ok(()));
    assert_eq!(
        raised,
        Err(ApiError::UnknownPath("XMO_INVALID_PATH_ERR".to_owned()))
    );
}

#[test]
fn non_path_action_error_is_never_suppressed() {
    // Arrange
    let reply = action_error_reply("XMO_NON_WRITABLE_PARAMETER_ERR");
    let mut session = Session::default();

    // Act
    let result = check_reply(&reply, &mut session, true);

    // Assert
    assert_eq!(
        result,
        Err(ApiError::NonWritableParameter(
            "XMO_NON_WRITABLE_PARAMETER_ERR".to_owned()
        ))
    );
}

#[test]
fn request_action_err_gate() {
    // Arrange — one action error behind a benign request description, one behind
    // a request-level error
    let benign_request = json!({
        "reply": {
            "error": {"description": "XMO_SOMETHING_ELSE"},
            "actions": [{"error": {"description": "XMO_UNKNOWN_PATH_ERR"}}],
        }
    });
    let auth_request = json!({
        "reply": {
            "error": {"description": "XMO_AUTHENTICATION_ERR"},
            "actions": [{"error": {"description": "XMO_UNKNOWN_PATH_ERR"}}],
        }
    });
    let mut session = Session::default();

    // Act
    let gated = check_reply(&benign_request, &mut session, true);
    let raised = check_reply(&auth_request, &mut session, true);

    // Assert
    assert_eq!(gated, Ok(()));
    assert_eq!(
        raised,
        Err(ApiError::Authentication(
            "XMO_AUTHENTICATION_ERR".to_owned()
        ))
    );
}

#[test]
fn action_ids_assigned_at_send() -> Result<(), serde_json::Error> {
    // Arrange — two actions whose constructors bake the id 0
    let first = WireAction::log_out();
    let second = WireAction::get_value("/x");
    assert_eq!((first.id, second.id), (Some(0), Some(0)));
    let envelope = Envelope {
        request: EnvelopeBody::new(0, 0, false, vec![first, second], 42, AUTH_KEY.to_owned()),
    };

    // Act
    let form = envelope.to_form()?;

    // Assert
    let (_, body) = form.first().expect("one form field");
    let value: Value = serde_json::from_str(body)?;
    let ids = value
        .pointer("/request/actions")
        .and_then(Value::as_array)
        .expect("actions array")
        .iter()
        .map(|action| action.get("id").and_then(Value::as_u64).expect("action id"))
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![0, 1]);
    Ok(())
}

#[test]
fn test_envelope_debug_redacts_auth_key() {
    // Arrange
    let envelope = Envelope {
        request: EnvelopeBody {
            id: 3,
            session_id: 7,
            priority: false,
            actions: vec![WireAction::log_out()],
            cnonce: 42,
            auth_key: AUTH_KEY.to_owned(),
        },
    };

    // Act
    let rendered = format!("{envelope:?}");

    // Assert
    assert!(!rendered.contains(AUTH_KEY));
    assert!(!rendered.contains("session_id: 7"));
    assert!(rendered.contains(r#"auth_key: "<redacted>""#));
    assert!(rendered.contains(r#"session_id: "<redacted>""#));
    assert!(rendered.contains("cnonce: 42"));
}

#[test]
fn test_wire_envelope_compact_matches_oracle()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let envelope = Envelope {
        request: EnvelopeBody::new(
            0,
            0,
            true,
            vec![WireAction::log_in("admin", false)],
            123_456,
            AUTH_KEY.to_owned(),
        ),
    };
    let expected = [
        r#"{"request":{"id":0,"session-id":0,"priority":true,"actions":["#,
        LOGIN_ACTION_JSON,
        r#"],"cnonce":123456,"auth-key":"test-auth-key"}}"#,
    ]
    .concat();

    // Act
    let form = envelope.to_form()?;

    // Assert
    assert_eq!(form, vec![("req".to_owned(), expected)]);
    Ok(())
}

#[test]
fn test_wire_login_action_matches_oracle() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let action = WireAction::log_in("admin", false);

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert
    assert_eq!(serialized, LOGIN_ACTION_JSON);
    let value: serde_json::Value = serde_json::from_str(&serialized)?;
    assert_eq!(value["parameters"]["user"], serde_json::json!("admin"));
    assert_eq!(value["parameters"]["persistent"], serde_json::json!(true));
    let session_options = value["parameters"]["session-options"]
        .as_object()
        .ok_or("session-options is an object")?;
    let keys = session_options
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        [
            "nss",
            "language",
            "context-flags",
            "capability-depth",
            "capability-flags",
            "time-format",
            "write-only-string",
            "undefined-write-only-string",
        ]
    );
    assert_eq!(
        value["parameters"]["session-options"]["capability-flags"],
        serde_json::json!({
            "name": true,
            "default-value": false,
            "restriction": true,
            "description": false,
        })
    );
    assert_eq!(
        value["parameters"]["session-options"]["context-flags"],
        serde_json::json!({"get-content-name": true, "local-time": true})
    );
    Ok(())
}

#[test]
fn test_wire_logout_action_is_minimal() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let action = WireAction::log_out();

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert
    assert_eq!(serialized, r#"{"id":0,"method":"logOut"}"#);
    Ok(())
}

#[test]
fn test_wire_get_value_action_has_options() -> Result<(), Box<dyn std::error::Error + Send + Sync>>
{
    // Arrange
    let action = WireAction::get_value("Device/DeviceInfo/SerialNumber");

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert
    assert_eq!(
        serialized,
        r#"{"id":0,"method":"getValue","xpath":"Device/DeviceInfo/SerialNumber","options":{}}"#
    );
    let value: serde_json::Value = serde_json::from_str(&serialized)?;
    assert_eq!(value.get("parameters"), None);
    Ok(())
}

#[test]
fn test_wire_get_value_with_options_matches_oracle_truthiness() {
    // Arrange — the oracle sends `options if options else {}` (`client.py:679`),
    // so only a truthy options value reaches the wire. Every falsy JSON value
    // becomes an empty object.
    let options = json!({"capability-flags": {"interface": true}});
    let falsy = [json!([]), json!(0), json!(""), json!(false)];

    // Act
    let with = WireAction::get_value_with_options("Device", Some(&options));
    let null = WireAction::get_value_with_options("Device", Some(&Value::Null));
    let absent = WireAction::get_value_with_options("Device", None);

    // Assert
    assert_eq!(with.options, Some(options));
    assert_eq!(null.options, Some(json!({})));
    assert_eq!(absent.options, Some(json!({})));
    for value in falsy {
        let action = WireAction::get_value_with_options("Device", Some(&value));
        assert_eq!(action.options, Some(json!({})), "options {value:?}");
    }
}

#[test]
fn test_wire_action_ids_are_baked_at_construction()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let login = WireAction::log_in("admin", false);
    let logout = WireAction::log_out();
    let value = WireAction::get_value("/x");
    let before = (login.id, logout.id, value.id);

    // Act
    serde_json::to_string(&login)?;
    serde_json::to_string(&logout)?;
    serde_json::to_string(&value)?;

    // Assert
    assert_eq!(before, (Some(0), Some(0), Some(0)));
    assert_eq!((login.id, logout.id, value.id), (Some(0), Some(0), Some(0)));
    Ok(())
}

#[test]
fn test_xpath_percent_encoding_uses_oracle_safe_set() {
    // Arrange
    let path = r#"/a-b_c.d~e[f]'g@h"i j€k?l&m"#;
    let expected = r#"/a-b_c.d~e[f]'g@h"i%20j%E2%82%ACk%3Fl%26m"#;

    // Act
    let action = WireAction::get_value(path);

    // Assert
    assert_eq!(action.xpath, Some(expected.to_owned()));
}

#[test]
fn action_shape() -> Result<(), serde_json::Error> {
    // Arrange
    let action = Action::get_value("Device/DeviceInfo/SerialNumber");

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert — the pre-send builder omits both `id` and `options`.
    assert_eq!(
        serialized,
        r#"{"method":"getValue","xpath":"Device/DeviceInfo/SerialNumber"}"#
    );
    Ok(())
}

#[test]
fn action_set_value() -> Result<(), serde_json::Error> {
    // Arrange
    let action = Action::set_value("Device/DeviceInfo/SerialNumber", json!(5));

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert — the JSON number stays a number, never a string.
    assert_eq!(
        serialized,
        r#"{"method":"setValue","xpath":"Device/DeviceInfo/SerialNumber","parameters":{"value":5}}"#
    );
    Ok(())
}

#[test]
fn action_add_child() -> Result<(), serde_json::Error> {
    // Arrange
    let action = Action::add_child("Device/DeviceInfo/Hosts/Host", json!("x"), Some(7));

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert
    assert_eq!(
        serialized,
        r#"{"method":"addChild","xpath":"Device/DeviceInfo/Hosts/Host","parameters":{"value":"x","uid":7}}"#
    );
    Ok(())
}

#[test]
fn action_add_child_without_uid() -> Result<(), serde_json::Error> {
    // Arrange
    let action = Action::add_child("Device/DeviceInfo/Hosts/Host", json!("x"), None);

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert — only `value` reaches the wire when `uid` is `None`.
    assert_eq!(
        serialized,
        r#"{"method":"addChild","xpath":"Device/DeviceInfo/Hosts/Host","parameters":{"value":"x"}}"#
    );
    Ok(())
}

#[test]
fn action_delete_child() -> Result<(), serde_json::Error> {
    // Arrange
    let action = Action::delete_child("Device/DeviceInfo/Hosts/Host");

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert
    assert_eq!(
        serialized,
        r#"{"method":"deleteChild","xpath":"Device/DeviceInfo/Hosts/Host"}"#
    );
    Ok(())
}

#[test]
fn action_logout_has_no_xpath() -> Result<(), serde_json::Error> {
    // Arrange
    let action = Action::logout();

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert — the oracle sends only the method (`saltrouter_cli/client.py:95-96`).
    assert_eq!(serialized, r#"{"method":"logOut"}"#);
    Ok(())
}

#[test]
fn action_login_matches_legacy_login_action() -> Result<(), serde_json::Error> {
    // Arrange — the legacy constructor bakes `id: 0`; the builder omits the key.
    let mut expected = serde_json::to_value(WireAction::log_in("admin", false))?;
    let expected_object = expected
        .as_object_mut()
        .expect("the wire action is an object");
    assert_eq!(expected_object.remove("id"), Some(json!(0)));

    // Act
    let legacy_mode = serde_json::to_value(Action::login("admin", false))?;
    let saltrouter_mode = serde_json::to_value(Action::login("admin", true))?;

    // Assert — the fixed `session-options` body and the persistent switch agree.
    assert_eq!(legacy_mode, expected);
    assert_eq!(
        legacy_mode["parameters"]["session-options"],
        expected["parameters"]["session-options"]
    );
    assert_eq!(legacy_mode["parameters"]["persistent"], json!(true));
    assert_eq!(saltrouter_mode["parameters"]["persistent"], json!("true"));
    Ok(())
}

#[test]
fn action_order_is_wire_order() -> Result<(), serde_json::Error> {
    // Arrange — one action with every key present and a two-field parameters
    // object, so the order test covers more than the `setValue` golden.
    let action = Action::add_child("Device/Hosts/Host", json!("x"), Some(9));

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert — the key order is `method`, `xpath`, `parameters`, then `value`
    // and `uid` (`saltrouter_cli/client.py:88-111`).
    assert_eq!(
        serialized,
        r#"{"method":"addChild","xpath":"Device/Hosts/Host","parameters":{"value":"x","uid":9}}"#
    );
    Ok(())
}

#[test]
fn reordered_action_object_fails_the_golden() -> Result<(), serde_json::Error> {
    // Arrange — the builder writes `method` before `xpath`, so its golden fixes
    // that byte order (`saltrouter_cli/client.py:88-96,201-203`).
    let action = Action::get_value("Device/X");
    let golden = serde_json::to_string(&action)?;
    let mut reordered = serde_json::Map::new();
    reordered.insert("xpath".to_owned(), json!("Device/X"));
    reordered.insert("method".to_owned(), json!("getValue"));

    // Act
    let reordered_json = serde_json::to_string(&reordered)?;
    let golden_value: Value = serde_json::from_str(&golden)?;

    // Assert — the two strings differ, because the key order differs, while the
    // parsed values compare equal, because `Value` equality ignores object
    // order. A golden that compared `Value` values would miss the reorder, so
    // every builder golden asserts the serialized string.
    assert_ne!(reordered_json, golden);
    assert_eq!(golden_value, Value::Object(reordered));
    Ok(())
}

#[test]
fn action_serialize_matches_wire() -> Result<(), serde_json::Error> {
    // Arrange — every builder, with each optional field present and absent.
    let actions = vec![
        Action::get_value("Device"),
        Action::get_value_with_options("Device", Some(json!({"capability-flags": {"name": true}}))),
        Action::get_value_with_options("Device", None),
        Action::set_value("Device", json!(5)),
        Action::set_value_with_options(
            "Device",
            json!(5),
            Some(json!({"capability-flags": {"name": true}})),
        ),
        Action::set_value_with_options("Device", json!(5), None),
        Action::add_child("Device", json!("x"), Some(7)),
        Action::add_child("Device", json!("x"), None),
        Action::delete_child("Device"),
        Action::rpc(Some("Device"), "reboot", Some(json!({"source": "GUI"}))),
        Action::rpc(Some("Device"), "reboot", None),
        Action::login("admin", false),
        Action::login("admin", true),
        Action::logout(),
    ];

    // Act
    let serialized = actions
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()?;
    let wire = actions
        .iter()
        .map(|action| serde_json::to_value(action.to_wire()))
        .collect::<Result<Vec<_>, _>>()?;

    // Assert — `Serialize` and the single `to_wire` builder never diverge.
    assert_eq!(serialized, wire);
    Ok(())
}

#[test]
fn action_get_value_with_options_golden() -> Result<(), serde_json::Error> {
    // Arrange — `action_serialize_matches_wire` compares parsed `Value`s, which
    // ignore object key order, so it cannot catch an `options` reorder.
    let get = Action::get_value_with_options(
        "Device/X",
        Some(json!({"capability-flags": {"name": true}})),
    );
    let set = Action::set_value_with_options("Device/X", json!(5), Some(json!({"a": 1})));

    // Act
    let get_json = serde_json::to_string(&get)?;
    let set_json = serde_json::to_string(&set)?;

    // Assert — the literal bytes fix the key order `method`, `xpath`,
    // (`parameters`,) then `options`.
    assert_eq!(
        get_json,
        r#"{"method":"getValue","xpath":"Device/X","options":{"capability-flags":{"name":true}}}"#
    );
    assert_eq!(
        set_json,
        r#"{"method":"setValue","xpath":"Device/X","parameters":{"value":5},"options":{"a":1}}"#
    );
    Ok(())
}

#[test]
fn action_get_value_xpath_verbatim() -> Result<(), serde_json::Error> {
    // Arrange — the reserved xpath bytes that the typed wire builder would
    // percent-encode.
    let xpath = r#"Device/Hosts/Host[Alias="Home"&@uid='1']"#;

    // Act
    let get_json = serde_json::to_string(&Action::get_value(xpath))?;
    let set_json = serde_json::to_string(&Action::set_value(xpath, json!(5)))?;

    // Assert — the pre-send builder sends the xpath unencoded; only the JSON
    // string escaping of `"` appears.
    assert_eq!(
        get_json,
        r#"{"method":"getValue","xpath":"Device/Hosts/Host[Alias=\"Home\"&@uid='1']"}"#
    );
    assert_eq!(
        set_json,
        r#"{"method":"setValue","xpath":"Device/Hosts/Host[Alias=\"Home\"&@uid='1']","parameters":{"value":5}}"#
    );
    Ok(())
}

#[test]
fn rpc_keeps_caller_parameters() -> Result<(), serde_json::Error> {
    // Arrange — the caller passes a method the oracle special-cases, plus its
    // own parameters.
    let action = Action::rpc(Some("Device"), "reboot", Some(json!({"source": "native"})));

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert — the method and the parameters reach the wire unchanged. The
    // generic primitive never rewrites `reboot` to the GUI override
    // (`saltrouter_cli/client.py:328-331`).
    assert_eq!(
        serialized,
        r#"{"method":"reboot","xpath":"Device","parameters":{"source":"native"}}"#
    );
    Ok(())
}

#[test]
fn rpc_defaults_parameters_to_empty_object() -> Result<(), serde_json::Error> {
    // Arrange — `None` parameters, which the oracle sends as `{}`.
    let action = Action::rpc(Some("Device"), "reboot", None);

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert — the `parameters` key is present and holds an empty object
    // (`saltrouter_cli/client.py:328-331`).
    assert_eq!(
        serialized,
        r#"{"method":"reboot","xpath":"Device","parameters":{}}"#
    );
    Ok(())
}

#[test]
fn rpc_reboot_dry_run_shape() -> Result<(), serde_json::Error> {
    // Arrange — the CLI layer (RE8) supplies the GUI override, not the library.
    let action = Action::rpc(Some("Device"), "reboot", Some(json!({"source": "GUI"})));

    // Act — serialization only: no client and no transport is built.
    let serialized = serde_json::to_string(&action)?;

    // Assert — the pre-send object omits `id`, because the envelope assigns it
    // at send (`saltrouter_cli/client.py:88-96,203`).
    assert_eq!(
        serialized,
        r#"{"method":"reboot","xpath":"Device","parameters":{"source":"GUI"}}"#
    );
    let value: Value = serde_json::from_str(&serialized)?;
    assert_eq!(value.get("id"), None);
    Ok(())
}

#[test]
fn rpc_without_xpath_omits_key() -> Result<(), serde_json::Error> {
    // Arrange — an action that targets no xpath and takes no parameters.
    let action = Action::rpc(None, "reinitialize", None);

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert — `xpath` is absent and `parameters` is still an empty object.
    assert_eq!(serialized, r#"{"method":"reinitialize","parameters":{}}"#);
    let value: Value = serde_json::from_str(&serialized)?;
    assert_eq!(value.get("xpath"), None);
    Ok(())
}

/// Hold the request-pipeline contract suite (`PARITY.md` §2.2-§2.3, §3.2).
///
/// The suite pins the legacy envelope as the wire contract; the module tests
/// keep the per-unit behaviour. There is one envelope golden here and no copy
/// of the error, session or retry tables.
mod contract {
    use super::*;

    #[test]
    fn legacy_envelope_contract() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Arrange — one read action, a real session id and cnonce, and an auth key.
        let envelope = Envelope {
            request: EnvelopeBody::new(
                7,
                12_345,
                false,
                vec![WireAction::get_value("Device/DeviceInfo/ModelName")],
                42,
                "deadbeef".to_owned(),
            ),
        };
        let expected = concat!(
            r#"{"request":{"id":7,"session-id":12345,"priority":false,"actions":["#,
            r#"{"id":0,"method":"getValue","xpath":"Device/DeviceInfo/ModelName","options":{}}"#,
            r#"],"cnonce":42,"auth-key":"deadbeef"}}"#
        );

        // Act
        let form = envelope.to_form()?;

        // Assert — one `req` field and the exact compact body, with no spaces.
        assert_eq!(form.len(), 1);
        let (field, body) = form.first().ok_or("the form holds one field")?;
        assert_eq!(field, "req");
        assert_eq!(body, expected);
        Ok(())
    }

    #[test]
    fn session_id_is_integer() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Arrange — a logged-in session id.
        let envelope = Envelope {
            request: EnvelopeBody::new(0, 12_345, false, Vec::new(), 0, String::new()),
        };
        let form = envelope.to_form()?;
        let (_, body) = form.first().ok_or("the form holds one field")?;
        let request: Value = serde_json::from_str(body)?;

        // Act
        let session_id = request
            .pointer("/request/session-id")
            .ok_or("session-id is present")?;

        // Assert — the oracle sends an int (`client.py:302`), never a string.
        assert_eq!(session_id, &json!(12_345));
        assert!(session_id.is_number());
        assert_eq!(session_id.as_str(), None);
        Ok(())
    }

    #[test]
    fn legacy_envelope_non_ascii_roundtrip() -> Result<(), Box<dyn std::error::Error + Send + Sync>>
    {
        // Arrange — a non-ASCII user value; the plan proves a decoded round-trip,
        // not Python's `\uXXXX` escaping (`PARITY.md` §7.4).
        let user = "usér";
        let envelope = Envelope {
            request: EnvelopeBody::new(
                0,
                0,
                true,
                vec![WireAction::log_in(user, false)],
                42,
                "deadbeef".to_owned(),
            ),
        };
        let form = envelope.to_form()?;
        let (_, body) = form.first().ok_or("the form holds one field")?;

        // Act — the form field decodes as UTF-8 and parses as JSON.
        let decoded = std::str::from_utf8(body.as_bytes())?;
        let request: Value = serde_json::from_str(decoded)?;

        // Assert — the literal character survives on both sides of the parse.
        assert!(decoded.contains(user));
        assert_eq!(
            request
                .pointer("/request/actions/0/parameters/user")
                .and_then(Value::as_str),
            Some(user)
        );
        Ok(())
    }
}

#[test]
fn parse_action_callback_error() {
    // Arrange — the action error carries the invalid path and the callback
    // carries the more specific unknown path.
    let sent = Action::get_value("Device/DeviceInfo/SerialNumber").to_wire();
    let got = json!({
        "error": {"code": 16_777_242, "description": "XMO_INVALID_PATH_ERR"},
        "callbacks": [{
            "result": {"code": 16_777_243, "description": "XMO_UNKNOWN_PATH_ERR"},
        }],
    });

    // Act
    let outcome = parse_outcome(&sent, &got);

    // Assert — the callback description wins over the action error.
    assert!(!outcome.ok);
    assert_eq!(outcome.value, None);
    assert_eq!(outcome.parameters, None);
    assert_eq!(outcome.capability, None);
    assert_eq!(
        outcome.error,
        Some(WireError {
            code: Some(16_777_243),
            description: Some("XMO_UNKNOWN_PATH_ERR".to_owned()),
        })
    );

    // Second case — an empty error node records both wire fields as absent.
    // The oracle treats `"error": {}` as success, so prove the failed-outcome
    // helper directly rather than through `parse_outcome`.
    let empty = error_outcome(&sent, &[], Some(&json!({})));

    // Assert
    assert_eq!(
        empty.error,
        Some(WireError {
            code: None,
            description: None,
        })
    );
}

#[test]
fn parse_action_value_one() {
    // Arrange — one callback whose value is wrapped in a single leaf key.
    let sent = Action::get_value("Device/DeviceInfo/SerialNumber").to_wire();
    let got = json!({"callbacks": [{"parameters": {"value": {"Leaf": 42}}}]});

    // Act
    let outcome = parse_outcome(&sent, &got);

    // Assert — the single-key wrapper is stripped to the scalar.
    assert!(outcome.ok);
    assert_eq!(outcome.value, Some(json!(42)));
    assert_eq!(outcome.parameters, None);
    assert_eq!(outcome.capability, None);
    assert_eq!(outcome.error, None);
}

#[test]
fn get_value_multi_match() {
    // Arrange — a predicate matched two nodes, so one callback arrives per node.
    let sent = Action::get_value("Device/Hosts/Hosts/Host[Active=\"true\"]/HostName").to_wire();
    let got = json!({
        "callbacks": [
            {"parameters": {"value": {"A": 1}}},
            {"parameters": {"value": {"B": 2}}},
        ],
    });

    // Act
    let outcome = parse_outcome(&sent, &got);

    // Assert — every unwrapped value reaches the outcome in callback order.
    assert!(outcome.ok);
    assert_eq!(outcome.value, Some(json!([1, 2])));
    assert_eq!(outcome.parameters, None);
    assert_eq!(outcome.error, None);
}

#[test]
fn parse_action_value_zero_callbacks() {
    // Arrange — a successful `getValue` with no matching callback.
    let sent = Action::get_value("Device/DeviceInfo/SerialNumber").to_wire();
    let got = json!({"callbacks": []});

    // Act
    let outcome = parse_outcome(&sent, &got);

    // Assert — no callback yields no value.
    assert!(outcome.ok);
    assert_eq!(outcome.value, None);
    assert_eq!(outcome.parameters, None);
    assert_eq!(outcome.error, None);
}

#[test]
fn unwrap_value() {
    // Arrange — a wrapped leaf, a scalar, an array and null.
    let wrapped = json!({"Leaf": 42});
    let scalar = json!(7);
    let array = json!([1, 2]);
    let null = Value::Null;

    // Act
    let from_wrapped = super::unwrap_value(&wrapped);
    let from_scalar = super::unwrap_value(&scalar);
    let from_array = super::unwrap_value(&array);
    let from_null = super::unwrap_value(&null);

    // Assert — only the single-key object changes.
    assert_eq!(from_wrapped, json!(42));
    assert_eq!(from_scalar, scalar);
    assert_eq!(from_array, array);
    assert_eq!(from_null, Value::Null);
}

#[test]
fn unwrap_value_multi_key_unchanged() {
    // Arrange — an object with two keys is not a leaf wrapper.
    let value = json!({"A": 1, "B": 2});

    // Act
    let unwrapped = super::unwrap_value(&value);

    // Assert
    assert_eq!(unwrapped, value);
}

#[test]
fn unwrap_value_empty_object() {
    // Arrange — an empty object carries no leaf wrapper.
    let value = json!({});

    // Act
    let unwrapped = super::unwrap_value(&value);

    // Assert
    assert_eq!(unwrapped, value);
}

#[test]
fn capability_passthrough() {
    // Arrange — the first callback parameters carry the capability.
    let sent = Action::get_value("Device/Firewall/Config").to_wire();
    let got = json!({
        "callbacks": [{
            "parameters": {
                "value": {"Capability": 1},
                "capability": {"name": true},
            },
        }],
    });

    // Act
    let outcome = parse_outcome(&sent, &got);

    // Assert — capability is visible on the outcome beside the unwrapped value.
    assert!(outcome.ok);
    assert_eq!(outcome.capability, Some(json!({"name": true})));
    assert_eq!(outcome.value, Some(json!(1)));
    assert_eq!(outcome.parameters, None);
}

#[test]
fn parse_action_non_get_value_empty_parameters() {
    // Arrange — a successful `setValue` with no callback.
    let sent = Action::set_value("Device/DeviceInfo/SerialNumber", json!(5)).to_wire();
    let got = json!({});

    // Act
    let outcome = parse_outcome(&sent, &got);

    // Assert — a non-`getValue` action exposes empty parameters and no value.
    assert!(outcome.ok);
    assert_eq!(outcome.parameters, Some(json!({})));
    assert_eq!(outcome.value, None);
    assert_eq!(outcome.capability, None);
    assert_eq!(outcome.error, None);
}

#[test]
fn is_action_error_success_code_is_not_error() {
    // Arrange — the numeric success code the oracle compares against
    // (`saltrouter_cli/client.py:40`).
    let node = json!({"code": 16_777_238});

    // Act
    let is_error = super::is_action_error(Some(&node));

    // Assert
    assert!(!is_error);
}

#[test]
fn parse_action_non_numeric_error_code_is_error() {
    // Arrange — the oracle compares the code to the success int, so a string,
    // float or bool code is an error even though it is not a numeric mismatch.
    let sent = Action::get_value("Device/Status").to_wire();
    let string_code = json!({"error": {"code": "0"}});
    let float_code = json!({"error": {"code": 1.5}});
    let bool_code = json!({"error": {"code": false}});

    // Act
    let from_string = parse_outcome(&sent, &string_code);
    let from_float = parse_outcome(&sent, &float_code);
    let from_bool = parse_outcome(&sent, &bool_code);

    // Assert — each is a failed outcome with no numeric code.
    assert!(!from_string.ok);
    assert!(!from_float.ok);
    assert!(!from_bool.ok);
    assert_eq!(
        from_string.error,
        Some(WireError {
            code: None,
            description: None,
        })
    );
}

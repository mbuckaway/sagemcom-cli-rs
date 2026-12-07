// SPDX-License-Identifier: MIT

use std::path::Path;

use serde_json::{Value, json};

use super::{Envelope, EnvelopeBody, WireAction, check_reply};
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
    assert_eq!((first.id, second.id), (0, 0));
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
    assert!(rendered.contains(r#"auth_key: "***""#));
    assert!(rendered.contains(r#"session_id: "***""#));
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
    assert_eq!(before, (0, 0, 0));
    assert_eq!((login.id, logout.id, value.id), (0, 0, 0));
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

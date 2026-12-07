// SPDX-License-Identifier: MIT

//! Hold the legacy request envelope and walk one reply for its errors.

use serde::Serialize;
use serde_json::Value;

use crate::errors::{
    ApiError, XMO_ACCESS_RESTRICTION_ERR, XMO_AUTHENTICATION_ERR, XMO_INVALID_PATH_ERR,
    XMO_INVALID_SESSION_ERR, XMO_LOGIN_RETRY_ERR, XMO_MAX_SESSION_COUNT_ERR, XMO_NO_ERR,
    XMO_OK_DESCRIPTION, XMO_REQUEST_ACTION_ERR, XMO_REQUEST_NO_ERR, XMO_UNKNOWN_PATH_ERR,
    from_error_description,
};
use crate::session::Session;

/// Hold the legacy request envelope.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Envelope {
    /// Set the request body.
    pub request: EnvelopeBody,
}

/// Hold the legacy request body in wire order.
///
/// `Debug` prints the session id and the auth key as `"***"`, because both are
/// session credentials.
#[derive(Clone, PartialEq, Serialize)]
pub struct EnvelopeBody {
    /// Set the request id.
    pub id: i64,
    /// Set the session id; the wire key is `session-id`.
    #[serde(rename = "session-id")]
    pub session_id: i32,
    /// Set the priority flag; `logIn` sends `true`.
    pub priority: bool,
    /// Set the ordered action list.
    pub actions: Vec<WireAction>,
    /// Set the client nonce.
    pub cnonce: u64,
    /// Set the auth key; the wire key is `auth-key`.
    #[serde(rename = "auth-key")]
    pub auth_key: String,
}

impl std::fmt::Debug for EnvelopeBody {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EnvelopeBody")
            .field("id", &self.id)
            .field("session_id", &"***")
            .field("priority", &self.priority)
            .field("actions", &self.actions)
            .field("cnonce", &self.cnonce)
            .field("auth_key", &"***")
            .finish()
    }
}

impl EnvelopeBody {
    /// Build one request body and set each action id to its position.
    ///
    /// The oracle enumerates the batch actions, so the ids run `0..n`
    /// (`client.py:674-682`; `saltrouter_cli/client.py:203`).
    #[expect(
        clippy::too_many_arguments,
        reason = "the six arguments are the exact oracle request-body fields"
    )]
    #[must_use]
    pub fn new(
        id: i64,
        session_id: i32,
        priority: bool,
        actions: Vec<WireAction>,
        cnonce: u64,
        auth_key: String,
    ) -> Self {
        let actions = actions
            .into_iter()
            .enumerate()
            .map(|(index, action)| WireAction {
                id: index as u64,
                ..action
            })
            .collect();
        Self {
            id,
            session_id,
            priority,
            actions,
            cnonce,
            auth_key,
        }
    }
}

/// Hold one legacy action in wire order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WireAction {
    /// Set the action id; [`EnvelopeBody::new`] rewrites it to the action index.
    pub id: u64,
    /// Set the action method, such as `logIn`.
    pub method: String,
    /// Set the percent-encoded xpath of a read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xpath: Option<String>,
    /// Set the parameters of an action that takes them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameters: Option<serde_json::Value>,
    /// Set the options of a read; an empty object is sent as `{}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<serde_json::Value>,
}

impl Envelope {
    /// Serialize the envelope as the single `req` form field.
    ///
    /// # Errors
    ///
    /// Return [`serde_json::Error`] when the envelope cannot be serialized.
    pub fn to_form(&self) -> Result<Vec<(String, String)>, serde_json::Error> {
        let json = serde_json::to_string(self)?;
        Ok(vec![("req".to_owned(), json)])
    }
}

impl WireAction {
    /// Build the oracle `logIn` action (`client.py:315-345`).
    ///
    /// The legacy API sends a JSON boolean and the saltrouter compat mode
    /// sends the string `"true"` (`client.py:331`; `sr_client.py:221`).
    #[must_use]
    pub fn log_in(user: &str, saltrouter: bool) -> Self {
        let persistent = if saltrouter {
            serde_json::Value::String("true".to_owned())
        } else {
            serde_json::Value::Bool(true)
        };
        Self {
            id: 0,
            method: "logIn".to_owned(),
            xpath: None,
            parameters: Some(serde_json::json!({
                "user": user,
                "persistent": persistent,
                "session-options": {
                    "nss": [{"name": "gtw", "uri": "http://sagemcom.com/gateway-data"}],
                    "language": "ident",
                    "context-flags": {"get-content-name": true, "local-time": true},
                    "capability-depth": 2,
                    "capability-flags": {
                        "name": true,
                        "default-value": false,
                        "restriction": true,
                        "description": false
                    },
                    "time-format": "ISO_8601",
                    "write-only-string": "_XMO_WRITE_ONLY_",
                    "undefined-write-only-string": "_XMO_UNDEFINED_WRITE_ONLY_"
                }
            })),
            options: None,
        }
    }

    /// Build the oracle `logOut` action (`client.py:580-582`).
    #[must_use]
    pub fn log_out() -> Self {
        Self {
            id: 0,
            method: "logOut".to_owned(),
            xpath: None,
            parameters: None,
            options: None,
        }
    }

    /// Build the oracle `reboot` action (`client.py:887-892`).
    ///
    /// The xpath carries no reserved byte, so it stays verbatim. The action
    /// sends no options.
    #[must_use]
    pub fn reboot() -> Self {
        Self {
            id: 0,
            method: "reboot".to_owned(),
            xpath: Some("Device".to_owned()),
            parameters: Some(serde_json::json!({"source": "GUI"})),
            options: None,
        }
    }

    /// Build the oracle `speedTestClient` action (`client.py:899-909`).
    ///
    /// `BlockTraffic` is a JSON boolean. The xpath carries no reserved byte, so
    /// it stays verbatim. The action sends no options.
    #[must_use]
    pub fn speed_test_client(block_traffic: bool) -> Self {
        Self {
            id: 0,
            method: "speedTestClient".to_owned(),
            xpath: Some(SPEED_TEST_XPATH.to_owned()),
            parameters: Some(serde_json::json!({"BlockTraffic": block_traffic})),
            options: None,
        }
    }

    /// Build the oracle `getVendorLogDownloadURI` action (`client.py:866-871`).
    ///
    /// The oracle quotes the xpath with the default `urllib.parse.quote` safe
    /// set `/`, so `[`, `@`, `=` and `'` are percent-encoded. The action sends
    /// no parameters and no options.
    #[must_use]
    pub fn vendor_log_download_uri() -> Self {
        Self {
            id: 0,
            method: "getVendorLogDownloadURI".to_owned(),
            xpath: Some(percent_encode_default(VENDOR_LOG_DOWNLOAD_XPATH)),
            parameters: None,
            options: None,
        }
    }

    /// Build the oracle `getValue` action with the caller's read options
    /// (`client.py:676-684`).
    ///
    /// The oracle sends `options if options else {}`, so an absent or falsy
    /// options value becomes an empty object.
    #[must_use]
    pub fn get_value_with_options(xpath: &str, options: Option<&Value>) -> Self {
        let options = match options {
            Some(value) if is_truthy(value) => value.clone(),
            _ => Value::Object(serde_json::Map::new()),
        };
        Self {
            id: 0,
            method: "getValue".to_owned(),
            xpath: Some(percent_encode_xpath(xpath)),
            parameters: None,
            options: Some(options),
        }
    }

    /// Build the oracle `getValue` action without read options
    /// (`client.py:676-684`).
    #[must_use]
    pub fn get_value(xpath: &str) -> Self {
        Self::get_value_with_options(xpath, None)
    }

    /// Build the oracle `setValue` action with the caller's write options
    /// (`client.py:718-727`).
    ///
    /// The oracle sends `options if options else {}`, so an absent or falsy
    /// options value becomes an empty object.
    #[must_use]
    pub fn set_value_with_options(xpath: &str, value: &str, options: Option<&Value>) -> Self {
        let options = match options {
            Some(raw) if is_truthy(raw) => raw.clone(),
            _ => Value::Object(serde_json::Map::new()),
        };
        Self {
            id: 0,
            method: "setValue".to_owned(),
            xpath: Some(percent_encode_xpath(xpath)),
            parameters: Some(serde_json::json!({"value": value})),
            options: Some(options),
        }
    }
}

/// Return whether Python's `if value` would accept the value.
///
/// The oracle sends `options if options else {}` (`client.py:679,723`), so
/// every falsy value — null, `false`, zero, the empty string, an empty list or
/// an empty object — becomes an empty object on the wire.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(object) => !object.is_empty(),
    }
}

/// Apply the `__send` and `throw_if_error` stages in oracle order.
///
/// An invalid session resets the session before the error is returned
/// (`client.py:279-283`). When `ignore_unknown_paths` is set, an action that
/// failed on a path that does not exist is skipped
/// (`action_error_exception_handler.py:42,64-65`).
pub(crate) fn check_reply(
    reply: &Value,
    session: &mut Session,
    ignore_unknown_paths: bool,
) -> Result<(), ApiError> {
    let description = error_description(reply)?;
    if description == XMO_REQUEST_NO_ERR || description == XMO_OK_DESCRIPTION {
        return Ok(());
    }
    if description == XMO_INVALID_SESSION_ERR {
        session.reset_after_invalid_session();
        return Err(ApiError::InvalidSession(description.to_owned()));
    }
    throw_if_error(reply, description, ignore_unknown_paths)
}

/// Return the request-level error description.
fn error_description(reply: &Value) -> Result<&str, ApiError> {
    reply
        .pointer("/reply/error/description")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::Protocol("reply.error.description is missing".to_owned()))
}

/// Raise for a request-level error, otherwise for the first failed action.
///
/// A request-level error wins before any action is inspected and is never
/// suppressed (`action_error_exception_handler.py:51-55,64-65`). A request
/// description that is neither a request-level error nor
/// `XMO_REQUEST_ACTION_ERR` returns `Ok`, matching the oracle
/// (`action_error_exception_handler.py:52-53`).
fn throw_if_error(
    reply: &Value,
    request_description: &str,
    ignore_unknown_paths: bool,
) -> Result<(), ApiError> {
    if is_request_error(request_description) {
        return Err(from_error_description(request_description));
    }
    if request_description != XMO_REQUEST_ACTION_ERR {
        return Ok(());
    }
    let actions = reply
        .pointer("/reply/actions")
        .and_then(Value::as_array)
        .ok_or_else(|| ApiError::Protocol("reply.actions is missing".to_owned()))?;
    for action in actions {
        let description = action
            .pointer("/error/description")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError::Protocol("action.error.description is missing".to_owned()))?;
        if description == XMO_NO_ERR || is_ignored_path_error(description, ignore_unknown_paths) {
            continue;
        }
        return Err(from_error_description(description));
    }
    Ok(())
}

/// Return whether a request-level description fails the whole request.
fn is_request_error(description: &str) -> bool {
    matches!(
        description,
        XMO_AUTHENTICATION_ERR
            | XMO_ACCESS_RESTRICTION_ERR
            | XMO_MAX_SESSION_COUNT_ERR
            | XMO_LOGIN_RETRY_ERR
    )
}

/// Return whether a path error is skipped under the caller's flag.
///
/// Only the two path descriptions are suppressed; any other action error still
/// raises (`action_error_exception_handler.py:26,64-65`).
fn is_ignored_path_error(description: &str, ignore_unknown_paths: bool) -> bool {
    ignore_unknown_paths && matches!(description, XMO_INVALID_PATH_ERR | XMO_UNKNOWN_PATH_ERR)
}

/// Return the upper-case hexadecimal digit for a nibble.
fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        _ => char::from(b'A' + (nibble - 10)),
    }
}

/// Percent-encode an xpath with the oracle safe set (`client.py:678`).
fn percent_encode_xpath(value: &str) -> String {
    percent_encode(value, is_xpath_safe)
}

/// Percent-encode a value with Python's default `urllib.parse.quote` safe set
/// (`client.py:868`).
///
/// Only `/` is added to Python's always-safe letters, digits and `-_.~`.
fn percent_encode_default(value: &str) -> String {
    percent_encode(value, is_default_quote_safe)
}

/// Percent-encode a value with the caller's safe-byte predicate.
fn percent_encode(value: &str, is_safe: fn(u8) -> bool) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if is_safe(byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(hex_digit(byte >> 4));
            encoded.push(hex_digit(byte & 0x0f));
        }
    }
    encoded
}

/// Return whether the byte stays unencoded in an xpath.
///
/// The set is `urllib.parse.quote` with the oracle safe characters `/=[]'@"`.
fn is_xpath_safe(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'-' | b'_' | b'.' | b'~' | b'/' | b'=' | b'[' | b']' | b'\'' | b'@' | b'"'
        )
}

/// Return whether the byte stays unencoded under the default `quote` safe set.
///
/// The set is Python's always-safe letters, digits and `-_.~` plus the default
/// `safe='/'`.
fn is_default_quote_safe(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/')
}

/// Set the legacy speed-test xpath (`client.py:905,913`).
pub(crate) const SPEED_TEST_XPATH: &str = "Device/IP/Diagnostics/SpeedTest";

/// Set the legacy vendor-log download xpath (`client.py:868`).
const VENDOR_LOG_DOWNLOAD_XPATH: &str = "Device/DeviceInfo/VendorLogFiles/VendorLogFile[@uid='1']";

#[cfg(test)]
mod tests;

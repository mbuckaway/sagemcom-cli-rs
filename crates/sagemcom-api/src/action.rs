// SPDX-License-Identifier: MIT

//! Hold the legacy request envelope, the raw action surface and its reply walk.
//!
//! [`Action`] is the pre-send raw action, [`ActionOutcome`] is its positional
//! reply result, and [`WireError`] is the action-level error it may carry.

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
pub(crate) struct Envelope {
    /// Set the request body.
    pub(crate) request: EnvelopeBody,
}

/// Hold the legacy request body in wire order.
///
/// `Debug` prints the session id and the auth key as `<redacted>`, because both
/// are session credentials.
#[derive(Clone, PartialEq, Serialize)]
pub(crate) struct EnvelopeBody {
    /// Set the request id.
    pub(crate) id: i64,
    /// Set the session id; the wire key is `session-id`.
    #[serde(rename = "session-id")]
    pub(crate) session_id: i32,
    /// Set the priority flag; `logIn` sends `true`.
    pub(crate) priority: bool,
    /// Set the ordered action list.
    pub(crate) actions: Vec<WireAction>,
    /// Set the client nonce.
    pub(crate) cnonce: u64,
    /// Set the auth key; the wire key is `auth-key`.
    #[serde(rename = "auth-key")]
    pub(crate) auth_key: String,
}

impl std::fmt::Debug for EnvelopeBody {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EnvelopeBody")
            .field("id", &self.id)
            .field("session_id", &"<redacted>")
            .field("priority", &self.priority)
            .field("actions", &self.actions)
            .field("cnonce", &self.cnonce)
            .field("auth_key", &"<redacted>")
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
    pub(crate) fn new(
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
                id: Some(index as u64),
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
pub(crate) struct WireAction {
    /// Set the action id; [`EnvelopeBody::new`] rewrites it to the action index.
    ///
    /// A pre-send builder leaves the id `None`, so the serialized action omits
    /// the key. The legacy constructors keep `Some(0)` for the typed path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) id: Option<u64>,
    /// Set the action method, such as `logIn`.
    pub(crate) method: String,
    /// Set the percent-encoded xpath of a read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) xpath: Option<String>,
    /// Set the parameters of an action that takes them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) parameters: Option<serde_json::Value>,
    /// Set the options of a read; an empty object is sent as `{}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) options: Option<serde_json::Value>,
}

/// Report one action-level error with its optional wire fields.
///
/// The oracle reads both fields with `.get`, so each stays `Option`
/// (`saltrouter_cli/client.py:280-287`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError {
    /// Set the numeric XMO error code; absent when the reply carries none.
    pub code: Option<i64>,
    /// Set the error description; absent when the reply carries none.
    pub description: Option<String>,
}

/// Report the outcome of one sent action at its input position.
///
/// The fields mirror the saltrouter oracle's per-action result
/// (`saltrouter_cli/client.py:274-299`). `value` is set only for `getValue`,
/// `parameters` only for another method, and `error` only when `ok` is false.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionOutcome {
    /// Set the method that was sent, such as `getValue`.
    pub method: String,
    /// Set the xpath that was sent, when the action carried one.
    pub xpath: Option<String>,
    /// Report whether the action succeeded.
    pub ok: bool,
    /// Set the unwrapped `getValue` result; `None` for another method or no
    /// callback.
    pub value: Option<Value>,
    /// Set the first callback parameters of a non-`getValue` action.
    pub parameters: Option<Value>,
    /// Set the first `getValue` callback capability when it carries one.
    pub capability: Option<Value>,
    /// Set the action error when `ok` is false.
    pub error: Option<WireError>,
}

/// Hold one raw XMO action before the envelope assigns its id.
///
/// The variant fields follow the saltrouter oracle's `action()` dict order
/// (`saltrouter_cli/client.py:88-103`). An xpath stays verbatim; only the
/// typed legacy builders percent-encode it.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Read one xpath. The `options` key is omitted when `None`.
    GetValue {
        /// Set the xpath to read.
        xpath: String,
        /// Set the read options; the oracle omits the key when `None`.
        options: Option<Value>,
    },
    /// Write one xpath value. The `options` key is omitted when `None`.
    SetValue {
        /// Set the xpath to write.
        xpath: String,
        /// Set the JSON value to write.
        value: Value,
        /// Set the write options; the oracle omits the key when `None`.
        options: Option<Value>,
    },
    /// Append one child node on an xpath.
    AddChild {
        /// Set the parent xpath.
        xpath: String,
        /// Set the JSON value of the new child.
        value: Value,
        /// Set the child uid; the oracle omits the key when `None`.
        uid: Option<i64>,
    },
    /// Delete one child node on an xpath.
    DeleteChild {
        /// Set the xpath to delete.
        xpath: String,
    },
    /// Call one arbitrary method on an optional xpath.
    Rpc {
        /// Set the method name, such as `reboot`.
        method: String,
        /// Set the target xpath; the oracle omits the key when `None`.
        xpath: Option<String>,
        /// Set the method parameters; the oracle sends `{}` when `None`.
        parameters: Option<Value>,
    },
    /// Log in as one user.
    Login {
        /// Set the user name.
        user: String,
        /// Set the saltrouter persistent switch; `true` sends the string `"true"`.
        saltrouter: bool,
    },
    /// Log out the current session.
    Logout,
}

impl Action {
    /// Build a `getValue` action without read options.
    ///
    /// The oracle sends the xpath verbatim and no `options` key
    /// (`saltrouter_cli/client.py:100-101`). This differs from the typed legacy
    /// `get_value` builder, which percent-encodes the xpath and always sends
    /// `options: {}` for the typed legacy path.
    #[must_use]
    pub fn get_value(xpath: &str) -> Self {
        Self::GetValue {
            xpath: xpath.to_owned(),
            options: None,
        }
    }

    /// Build a `getValue` action with caller read options.
    ///
    /// The oracle sends the xpath verbatim and omits `options` when `options`
    /// is `None` (`saltrouter_cli/client.py:100-103`).
    #[must_use]
    pub fn get_value_with_options(xpath: &str, options: Option<Value>) -> Self {
        Self::GetValue {
            xpath: xpath.to_owned(),
            options,
        }
    }

    /// Build a `setValue` action without write options.
    ///
    /// The parameters are `{"value": value}`, and the xpath stays verbatim
    /// (`saltrouter_cli/client.py:102-103`).
    #[must_use]
    pub fn set_value(xpath: &str, value: Value) -> Self {
        Self::SetValue {
            xpath: xpath.to_owned(),
            value,
            options: None,
        }
    }

    /// Build a `setValue` action with caller write options.
    ///
    /// The oracle omits `options` when `options` is `None`
    /// (`saltrouter_cli/client.py:100-103`).
    #[must_use]
    pub fn set_value_with_options(xpath: &str, value: Value, options: Option<Value>) -> Self {
        Self::SetValue {
            xpath: xpath.to_owned(),
            value,
            options,
        }
    }

    /// Build an `addChild` action for one child value.
    ///
    /// The parameters are `{"value": value}` plus `uid` only when `uid` is
    /// `Some` (`saltrouter_cli/client.py:101,107-111`).
    #[must_use]
    pub fn add_child(xpath: &str, value: Value, uid: Option<i64>) -> Self {
        Self::AddChild {
            xpath: xpath.to_owned(),
            value,
            uid,
        }
    }

    /// Build a `deleteChild` action for one xpath.
    ///
    /// The oracle sends no parameters (`saltrouter_cli/client.py:114-115`).
    #[must_use]
    pub fn delete_child(xpath: &str) -> Self {
        Self::DeleteChild {
            xpath: xpath.to_owned(),
        }
    }

    /// Build one arbitrary RPC action from its xpath, method and parameters.
    ///
    /// The builder never inspects the method. A `None` parameters value becomes
    /// an empty object (`saltrouter_cli/client.py:328-331`).
    #[must_use]
    pub fn rpc(xpath: Option<&str>, method: &str, parameters: Option<Value>) -> Self {
        Self::Rpc {
            method: method.to_owned(),
            xpath: xpath.map(str::to_owned),
            parameters,
        }
    }

    /// Build a `logIn` action that matches the legacy login body.
    ///
    /// The builder delegates to the legacy `log_in` wire builder, so the fixed
    /// `session-options` body and the persistent boolean/string switch stay in
    /// one place (`saltrouter_cli/client.py:88-96,221-229`).
    #[must_use]
    pub fn login(user: &str, saltrouter: bool) -> Self {
        Self::Login {
            user: user.to_owned(),
            saltrouter,
        }
    }

    /// Build a `logOut` action with no xpath and no parameters.
    ///
    /// The oracle sends only the method (`saltrouter_cli/client.py:95-96`).
    #[must_use]
    pub fn logout() -> Self {
        Self::Logout
    }

    /// Build the wire object with no id.
    ///
    /// The envelope assigns the id at send, so the pre-send builder leaves the
    /// id `None` and the serialized action omits the key
    /// (`saltrouter_cli/client.py:88-96,203`).
    #[must_use]
    pub(crate) fn to_wire(&self) -> WireAction {
        let mut wire = match self {
            Self::GetValue { xpath, options } => {
                WireAction::without_id("getValue", Some(xpath.as_str()), None, options.clone())
            }
            Self::SetValue {
                xpath,
                value,
                options,
            } => WireAction::without_id(
                "setValue",
                Some(xpath.as_str()),
                Some(serde_json::json!({"value": value})),
                options.clone(),
            ),
            Self::AddChild { xpath, value, uid } => WireAction::without_id(
                "addChild",
                Some(xpath.as_str()),
                Some(add_child_parameters(value, *uid)),
                None,
            ),
            Self::DeleteChild { xpath } => {
                WireAction::without_id("deleteChild", Some(xpath.as_str()), None, None)
            }
            Self::Rpc {
                method,
                xpath,
                parameters,
            } => WireAction::without_id(
                method,
                xpath.as_deref(),
                Some(rpc_parameters(parameters.as_ref())),
                None,
            ),
            Self::Login { user, saltrouter } => WireAction::log_in(user, *saltrouter),
            Self::Logout => WireAction::log_out(),
        };
        wire.id = None;
        wire
    }
}

/// Build the `addChild` parameters with `value` and an optional `uid`.
///
/// The oracle inserts `value` first and `uid` only when it is present
/// (`saltrouter_cli/client.py:107-111`).
fn add_child_parameters(value: &Value, uid: Option<i64>) -> Value {
    let mut parameters = serde_json::Map::new();
    parameters.insert("value".to_owned(), value.clone());
    if let Some(uid) = uid {
        parameters.insert("uid".to_owned(), Value::from(uid));
    }
    Value::Object(parameters)
}

/// Build the RPC parameters, with an empty object when the caller passes none
/// (`saltrouter_cli/client.py:328-331`).
fn rpc_parameters(parameters: Option<&Value>) -> Value {
    parameters.cloned().unwrap_or_else(empty_object)
}

impl Serialize for Action {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.to_wire().serialize(serializer)
    }
}

impl Envelope {
    /// Serialize the envelope as the single `req` form field.
    ///
    /// # Errors
    ///
    /// Return [`serde_json::Error`] when the envelope cannot be serialized.
    pub(crate) fn to_form(&self) -> Result<Vec<(String, String)>, serde_json::Error> {
        let json = serde_json::to_string(self)?;
        Ok(vec![("req".to_owned(), json)])
    }
}

impl WireAction {
    /// Build one action with no id; the envelope assigns the id at send.
    #[expect(
        clippy::too_many_arguments,
        reason = "the four arguments are the exact wire-action fields"
    )]
    fn without_id(
        method: &str,
        xpath: Option<&str>,
        parameters: Option<Value>,
        options: Option<Value>,
    ) -> Self {
        Self {
            id: None,
            method: method.to_owned(),
            xpath: xpath.map(str::to_owned),
            parameters,
            options,
        }
    }

    /// Build the oracle `logIn` action (`client.py:315-345`).
    ///
    /// The legacy API sends a JSON boolean and the saltrouter compat mode
    /// sends the string `"true"` (`client.py:331`; `sr_client.py:221`).
    #[must_use]
    pub(crate) fn log_in(user: &str, saltrouter: bool) -> Self {
        let persistent = if saltrouter {
            serde_json::Value::String("true".to_owned())
        } else {
            serde_json::Value::Bool(true)
        };
        Self {
            id: Some(0),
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
    pub(crate) fn log_out() -> Self {
        Self {
            id: Some(0),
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
    pub(crate) fn reboot() -> Self {
        Self {
            id: Some(0),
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
    pub(crate) fn speed_test_client(block_traffic: bool) -> Self {
        Self {
            id: Some(0),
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
    pub(crate) fn vendor_log_download_uri() -> Self {
        Self {
            id: Some(0),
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
    pub(crate) fn get_value_with_options(xpath: &str, options: Option<&Value>) -> Self {
        let options = match options {
            Some(value) if is_truthy(value) => value.clone(),
            _ => Value::Object(serde_json::Map::new()),
        };
        Self {
            id: Some(0),
            method: "getValue".to_owned(),
            xpath: Some(percent_encode_xpath(xpath)),
            parameters: None,
            options: Some(options),
        }
    }

    /// Build the oracle `getValue` action without read options
    /// (`client.py:676-684`).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn get_value(xpath: &str) -> Self {
        Self::get_value_with_options(xpath, None)
    }

    /// Build the oracle `setValue` action with the caller's write options
    /// (`client.py:718-727`).
    ///
    /// The oracle sends `options if options else {}`, so an absent or falsy
    /// options value becomes an empty object.
    #[must_use]
    pub(crate) fn set_value_with_options(
        xpath: &str,
        value: &str,
        options: Option<&Value>,
    ) -> Self {
        let options = match options {
            Some(raw) if is_truthy(raw) => raw.clone(),
            _ => Value::Object(serde_json::Map::new()),
        };
        Self {
            id: Some(0),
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

/// Return the request-level error code and description of one reply.
///
/// The code stays optional because a reply may carry only the description
/// (`fixtures/python-sagemcom-api/login_invalid_session.json`).
pub(crate) fn reply_error(reply: &Value) -> Result<(Option<i64>, &str), ApiError> {
    let code = reply.pointer("/reply/error/code").and_then(Value::as_i64);
    let description = error_description(reply)?;
    Ok((code, description))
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

/// Set the numeric `XMO_NO_ERR` code the oracle compares against
/// (`saltrouter_cli/client.py:40`).
const XMO_NO_ERR_CODE: i64 = 16_777_238;

/// Build one positional outcome from the sent action and its reply action.
///
/// Mirror the oracle's `_parse_action` (`saltrouter_cli/client.py:274-299`). A
/// callback `result.code` that is not `XMO_NO_ERR` takes precedence over the
/// action `error.code`. A `getValue` maps every callback value through
/// [`unwrap_value`] and returns one scalar, a JSON array for several matches,
/// or `None` for no callback, plus the first callback capability when present.
/// Another method exposes its first callback parameters. The `code` and
/// `description` fields stay `Option` because the oracle reads them with
/// `.get`.
#[must_use]
pub(crate) fn parse_outcome(sent: &WireAction, got: &Value) -> ActionOutcome {
    let callbacks = callbacks_of(got);
    let action_error = got.get("error");
    if is_action_error(action_error) {
        return error_outcome(sent, &callbacks, action_error);
    }
    let first_parameters = callbacks
        .first()
        .and_then(|callback| callback.get("parameters"));
    if sent.method == "getValue" {
        value_outcome(sent, &callbacks, first_parameters)
    } else {
        parameters_outcome(sent, first_parameters)
    }
}

/// Build the failed outcome of one action, preferring a callback result error.
fn error_outcome(
    sent: &WireAction,
    callbacks: &[&Value],
    action_error: Option<&Value>,
) -> ActionOutcome {
    let error_node = callbacks
        .iter()
        .map(|callback| callback.get("result"))
        .find(|result| is_action_error(*result))
        .unwrap_or(action_error);
    ActionOutcome {
        method: sent.method.clone(),
        xpath: sent.xpath.clone(),
        ok: false,
        value: None,
        parameters: None,
        capability: None,
        error: Some(wire_error(error_node)),
    }
}

/// Build the successful outcome of one `getValue`.
fn value_outcome(
    sent: &WireAction,
    callbacks: &[&Value],
    first_parameters: Option<&Value>,
) -> ActionOutcome {
    let values = callbacks
        .iter()
        .map(|callback| {
            callback
                .pointer("/parameters/value")
                .map_or(Value::Null, unwrap_value)
        })
        .collect::<Vec<_>>();
    let value = if values.len() > 1 {
        Some(Value::Array(values))
    } else {
        values.into_iter().next()
    };
    ActionOutcome {
        method: sent.method.clone(),
        xpath: sent.xpath.clone(),
        ok: true,
        value,
        parameters: None,
        capability: first_parameters
            .and_then(|parameters| parameters.get("capability"))
            .cloned(),
        error: None,
    }
}

/// Build the successful outcome of a non-`getValue` action.
fn parameters_outcome(sent: &WireAction, first_parameters: Option<&Value>) -> ActionOutcome {
    ActionOutcome {
        method: sent.method.clone(),
        xpath: sent.xpath.clone(),
        ok: true,
        value: None,
        parameters: Some(first_parameters.cloned().unwrap_or_else(empty_object)),
        capability: None,
        error: None,
    }
}

/// Return the callback list of one reply action.
fn callbacks_of(got: &Value) -> Vec<&Value> {
    got.get("callbacks")
        .and_then(Value::as_array)
        .map(|callbacks| callbacks.iter().collect())
        .unwrap_or_default()
}

/// Return whether a node carries a present code other than the numeric
/// `XMO_NO_ERR_CODE`.
///
/// The oracle compares the code to the success integer
/// (`saltrouter_cli/client.py:40`), so a string, float or bool code is an
/// error. An absent code, or an empty error object, is success.
fn is_action_error(node: Option<&Value>) -> bool {
    node.and_then(|value| value.get("code"))
        .is_some_and(|code| code.as_i64() != Some(XMO_NO_ERR_CODE))
}

/// Read the optional numeric code and description of one error node.
fn wire_error(node: Option<&Value>) -> WireError {
    WireError {
        code: node
            .and_then(|value| value.get("code"))
            .and_then(Value::as_i64),
        description: node
            .and_then(|value| value.get("description"))
            .and_then(Value::as_str)
            .map(str::to_owned),
    }
}

/// Strip the single `{LeafName: value}` wrapper of a `getValue` result.
///
/// A single-key object yields its only value; every other value — an object
/// with zero or several keys, a scalar, an array or null — returns unchanged
/// (`saltrouter_cli/client.py:343-347`).
fn unwrap_value(value: &Value) -> Value {
    match value {
        Value::Object(map) if map.len() == 1 => map.values().next().cloned().unwrap_or(Value::Null),
        other => other.clone(),
    }
}

/// Return one empty JSON object for an action without callback parameters.
fn empty_object() -> Value {
    Value::Object(serde_json::Map::new())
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

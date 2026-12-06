// SPDX-License-Identifier: MIT

//! Provide the legacy client for `login`, `logout` and `get_value_by_xpath`.

use std::fmt;

use serde_json::Value;

use crate::auth::{API_ENDPOINT, auth_key_sha512, credential_sha512, sha512_hex};
use crate::errors::{
    ApiError, XMO_ACCESS_RESTRICTION_ERR, XMO_AUTHENTICATION_ERR, XMO_INVALID_SESSION_ERR,
    XMO_LOGIN_RETRY_ERR, XMO_MAX_SESSION_COUNT_ERR, XMO_NO_ERR, XMO_OK_DESCRIPTION,
    XMO_REQUEST_ACTION_ERR, XMO_REQUEST_NO_ERR, from_error_description, from_legacy_status,
    from_transport,
};
use crate::session::Session;
use crate::transport::{Envelope, EnvelopeBody, HttpRequest, Transport, WireAction};

/// Set the exclusive upper bound of the client nonce (`client.py:151`).
const NONCE_UPPER_LIMIT: u32 = 500_000;

/// Hold the connection settings of one client.
#[derive(Clone, PartialEq, Eq)]
pub struct ClientConfig {
    /// Set the modem host, either a bare address or a full URL.
    pub host: String,
    /// Set the login user.
    pub user: String,
    /// Set the login password; never printed by `Debug`.
    pub password: String,
}

impl fmt::Debug for ClientConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClientConfig")
            .field("host", &self.host)
            .field("user", &self.user)
            .field("password", &"<redacted>")
            .finish()
    }
}

/// Supply one client nonce per request.
///
/// The nonce is regenerated on every request (`client.py:293-295`). It never
/// enters a digest as a source of randomness; it is an input value only.
pub trait NonceSource: Send {
    /// Return the next nonce.
    fn next(&mut self) -> u32;
}

/// Draw each nonce from the operating system random generator.
#[derive(Debug, Default, Clone, Copy)]
pub struct RandNonceSource;

impl NonceSource for RandNonceSource {
    fn next(&mut self) -> u32 {
        use rand::Rng as _;
        rand::rng().random_range(0..NONCE_UPPER_LIMIT)
    }
}

/// Hold one legacy API session.
pub struct Client<T: Transport> {
    transport: T,
    config: ClientConfig,
    session: Session,
    nonce: Box<dyn NonceSource>,
}

impl<T: Transport> fmt::Debug for Client<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Client")
            .field("config", &self.config)
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

impl<T: Transport> Client<T> {
    /// Build one client around a transport and a nonce source.
    pub fn new(transport: T, config: ClientConfig, nonce: impl NonceSource + 'static) -> Self {
        Self {
            transport,
            config,
            session: Session::default(),
            nonce: Box::new(nonce),
        }
    }

    /// Log in with the legacy `logIn` action.
    ///
    /// The request id, nonce and auth key are regenerated for this request.
    /// On success the session id and server nonce come from the first callback
    /// of the first action (`client.py:315-360`).
    ///
    /// # Errors
    ///
    /// Return [`ApiError`] for an HTTP status, a reply error, a transport
    /// failure, an undecodable reply, or a reply without a session id or nonce.
    pub async fn login(&mut self) -> Result<(), ApiError> {
        let reply = self
            .send(vec![WireAction::log_in(&self.config.user)], true)
            .await?;
        let id = reply
            .pointer("/reply/actions/0/callbacks/0/parameters/id")
            .and_then(Value::as_i64)
            .ok_or_else(|| ApiError::Unauthorized("login reply has no session id".to_owned()))?;
        let nonce = reply
            .pointer("/reply/actions/0/callbacks/0/parameters/nonce")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError::Unauthorized("login reply has no nonce".to_owned()))?;
        let id = i32::try_from(id)
            .map_err(|_| ApiError::Unauthorized("session id is out of range".to_owned()))?;
        self.session.id = id;
        self.session.nonce.clear();
        self.session.nonce.push_str(nonce);
        Ok(())
    }

    /// Log out with the legacy `logOut` action.
    ///
    /// The session clears only after the reply succeeds (`client.py:575-585`).
    ///
    /// # Errors
    ///
    /// Return [`ApiError`] for an HTTP status, a reply error, a transport
    /// failure, or an undecodable reply.
    pub async fn logout(&mut self) -> Result<(), ApiError> {
        self.send(vec![WireAction::log_out()], false).await?;
        self.session.reset_after_logout();
        Ok(())
    }

    /// Return the raw value of one xpath expression.
    ///
    /// The value is returned verbatim. The oracle applies
    /// `humps.decamelize(value)` (`client.py:228`), which is a no-op for the
    /// committed `xpath_value` fixture ("UP") but lowercases other CamelCase
    /// strings. The typed decamelize mapping belongs to the model layer, so
    /// this method does not apply it.
    ///
    /// # Errors
    ///
    /// Return [`ApiError`] for an HTTP status, a reply error, a transport
    /// failure, an undecodable reply, or a reply without the requested value.
    pub async fn get_value_by_xpath(&mut self, xpath: &str) -> Result<Value, ApiError> {
        let reply = self.send(vec![WireAction::get_value(xpath)], false).await?;
        reply
            .pointer("/reply/actions/0/callbacks/0/parameters/value")
            .cloned()
            .ok_or_else(|| ApiError::Protocol("reply has no parameters.value".to_owned()))
    }

    /// Advance the request counters and send one envelope.
    async fn send(&mut self, actions: Vec<WireAction>, priority: bool) -> Result<Value, ApiError> {
        let envelope = self.begin_request(actions, priority);
        let request = HttpRequest {
            method: reqwest::Method::POST,
            url: endpoint(&self.config.host),
            form: envelope
                .to_form()
                .map_err(|error| ApiError::Protocol(error.to_string()))?,
            headers: Vec::new(),
        };
        let response = self
            .transport
            .execute(request)
            .await
            .map_err(|error| from_transport(&error))?;
        if response.status != 200 {
            return Err(from_legacy_status(response.status));
        }
        let reply = decode_reply(&response.body)?;
        check_reply(&reply, &mut self.session)?;
        Ok(reply)
    }

    /// Build the next envelope and mutate the request id and nonce.
    fn begin_request(&mut self, actions: Vec<WireAction>, priority: bool) -> Envelope {
        let request_id = self.session.next_request_id();
        let cnonce = self.nonce.next();
        let password_hash = sha512_hex(&self.config.password);
        let credential = credential_sha512(&self.config.user, &self.session.nonce, &password_hash);
        let auth_key = auth_key_sha512(&credential, request_id, cnonce);
        Envelope {
            request: EnvelopeBody {
                id: request_id,
                session_id: self.session.id,
                priority,
                actions,
                cnonce,
                auth_key,
            },
        }
    }
}

/// Build the legacy endpoint URL.
///
/// A host that starts with `http://` or `https://` is used as given; a bare
/// host uses the oracle default scheme `http` (`client.py:94`).
fn endpoint(host: &str) -> String {
    if host.starts_with("http://") || host.starts_with("https://") {
        format!("{host}{API_ENDPOINT}")
    } else {
        format!("http://{host}{API_ENDPOINT}")
    }
}

/// Decode the reply body the way the oracle does.
fn decode_reply(body: &[u8]) -> Result<Value, ApiError> {
    match std::str::from_utf8(body) {
        Ok(text) => parse_reply(text),
        Err(_) => parse_reply(&String::from_utf8_lossy(body)),
    }
}

/// Parse one JSON reply.
fn parse_reply(text: &str) -> Result<Value, ApiError> {
    serde_json::from_str(text).map_err(|error| ApiError::Protocol(error.to_string()))
}

/// Apply the `__send` and `throw_if_error` stages in oracle order.
fn check_reply(reply: &Value, session: &mut Session) -> Result<(), ApiError> {
    let description = error_description(reply)?;
    if description == XMO_REQUEST_NO_ERR || description == XMO_OK_DESCRIPTION {
        return Ok(());
    }
    if description == XMO_INVALID_SESSION_ERR {
        session.reset_after_invalid_session();
        return Err(ApiError::InvalidSession(description.to_owned()));
    }
    throw_if_error(reply, description)
}

/// Return the request-level error description.
fn error_description(reply: &Value) -> Result<&str, ApiError> {
    reply
        .pointer("/reply/error/description")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::Protocol("reply.error.description is missing".to_owned()))
}

/// Raise for a request-level error, otherwise for the first failed action.
fn throw_if_error(reply: &Value, request_description: &str) -> Result<(), ApiError> {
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
        if description == XMO_NO_ERR {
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

#[cfg(test)]
mod tests;

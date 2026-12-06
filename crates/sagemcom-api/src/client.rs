// SPDX-License-Identifier: MIT

//! Provide the legacy client for `login`, `logout` and `get_value_by_xpath`.

use std::fmt;

use serde_json::Value;

use crate::action::{self, Envelope, EnvelopeBody, WireAction};
use crate::auth::{self, API_ENDPOINT, auth_key_sha512, credential_sha512, sha512_hex};
use crate::errors::{ApiError, from_legacy_status, from_transport};
use crate::retry::{self, RetryPolicy, TokioClock};
use crate::session::Session;
use crate::transport::{HttpRequest, Transport};

/// Hold the connection settings of one client.
pub struct ClientConfig {
    /// Set the modem host, either a bare address or a full URL.
    pub host: String,
    /// Set the login user.
    pub user: String,
    /// Set the login password; never printed by `Debug`.
    pub password: String,
    /// Switch the saltrouter compat policies: the cnonce range, the request
    /// id wrap, the `logIn` priority and its persistent flag.
    pub saltrouter_compat: bool,
}

impl fmt::Debug for ClientConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClientConfig")
            .field("host", &self.host)
            .field("user", &self.user)
            .field("password", &"<redacted>")
            .field("saltrouter_compat", &self.saltrouter_compat)
            .finish()
    }
}

/// Supply one client nonce per request.
///
/// The nonce is regenerated on every request (`client.py:293-295`). It never
/// enters a digest as a source of randomness; it is an input value only.
pub trait NonceSource: Send {
    /// Return the next nonce, drawn below `upper_exclusive`.
    fn next(&mut self, upper_exclusive: u64) -> u64;
}

/// Draw each nonce from the operating system random generator.
#[derive(Debug, Default, Clone, Copy)]
pub struct RandNonceSource;

impl NonceSource for RandNonceSource {
    fn next(&mut self, upper_exclusive: u64) -> u64 {
        use rand::Rng as _;
        rand::rng().random_range(0..upper_exclusive.max(1))
    }
}

/// Hold the per-request flags that shape one legacy envelope.
#[derive(Debug, Clone, Copy)]
struct SendOptions {
    /// Set the priority flag; `logIn` sends `true`.
    priority: bool,
    /// Skip action errors for a path that does not exist.
    ignore_unknown_paths: bool,
    /// Select how the transport failure is retried.
    policy: RetryPolicy,
}

/// Hold one legacy API session.
pub struct Client<T: Transport> {
    transport: T,
    config: ClientConfig,
    session: Session,
    nonce: Box<dyn NonceSource>,
    clock: TokioClock,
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
            clock: TokioClock,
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
    /// Return [`ApiError::LoginTimeout`] when the login request times out.
    /// Return [`ApiError`] for an HTTP status, a reply error, any other
    /// transport failure, an undecodable reply, or a reply without a session
    /// id or nonce.
    pub async fn login(&mut self) -> Result<(), ApiError> {
        let reply = self
            .send(
                vec![WireAction::log_in(
                    &self.config.user,
                    self.config.saltrouter_compat,
                )],
                SendOptions {
                    priority: !self.config.saltrouter_compat,
                    ignore_unknown_paths: false,
                    policy: RetryPolicy::Full,
                },
            )
            .await
            .map_err(|error| match error {
                ApiError::Timeout => ApiError::LoginTimeout,
                other => other,
            })?;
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
        self.session.store_login(id, nonce);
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
        self.send(
            vec![WireAction::log_out()],
            SendOptions {
                priority: false,
                ignore_unknown_paths: false,
                policy: RetryPolicy::Full,
            },
        )
        .await?;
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
    /// The oracle's auth layer wraps the plural read (`client.py:653-663`), so
    /// this method inherits it: when the read fails with a re-login trigger
    /// (`Authentication`, `LoginRetry`, `LoginTimeout` or `InvalidSession`),
    /// it logs in once and retries the read once. A second failure propagates
    /// unchanged, and a successful read never logs in. The layer sits outside
    /// the transport retry loop.
    ///
    /// # Errors
    ///
    /// Return [`ApiError`] for an HTTP status, a reply error, a transport
    /// failure, an undecodable reply, a reply without the requested value, or
    /// a failed re-login.
    pub async fn get_value_by_xpath(&mut self, xpath: &str) -> Result<Value, ApiError> {
        match self.read_value(xpath).await {
            Err(error) if error.is_relogin_trigger() => {
                self.login().await?;
                self.read_value(xpath).await
            }
            result => result,
        }
    }

    /// Perform one xpath read without the auth re-login layer.
    async fn read_value(&mut self, xpath: &str) -> Result<Value, ApiError> {
        let reply = self
            .send(
                vec![WireAction::get_value(xpath)],
                SendOptions {
                    priority: false,
                    ignore_unknown_paths: false,
                    policy: RetryPolicy::Full,
                },
            )
            .await?;
        reply
            .pointer("/reply/actions/0/callbacks/0/parameters/value")
            .cloned()
            .ok_or_else(|| ApiError::Protocol("reply has no parameters.value".to_owned()))
    }

    /// Advance the request counters and send one envelope.
    async fn send(
        &mut self,
        actions: Vec<WireAction>,
        options: SendOptions,
    ) -> Result<Value, ApiError> {
        let envelope = self.begin_request(actions, options.priority);
        let request = HttpRequest {
            method: reqwest::Method::POST,
            url: endpoint(&self.config.host),
            form: envelope
                .to_form()
                .map_err(|error| ApiError::Protocol(error.to_string()))?,
        };
        let response = retry::run(options.policy, &self.clock, || {
            self.transport.execute(request.clone())
        })
        .await
        .map_err(|error| from_transport(&error))?;
        if response.status != 200 {
            return Err(from_legacy_status(response.status));
        }
        let reply = decode_reply(&response.body)?;
        action::check_reply(&reply, &mut self.session, options.ignore_unknown_paths)?;
        Ok(reply)
    }

    /// Build the next envelope and mutate the request id and nonce.
    fn begin_request(&mut self, actions: Vec<WireAction>, priority: bool) -> Envelope {
        let request_id = self.session.next_request_id(self.config.saltrouter_compat);
        let cnonce = self
            .nonce
            .next(auth::nonce_upper(self.config.saltrouter_compat));
        let password_hash = sha512_hex(&self.config.password);
        let credential = credential_sha512(&self.config.user, self.session.nonce(), &password_hash);
        let auth_key = auth_key_sha512(&credential, request_id, cnonce);
        Envelope {
            request: EnvelopeBody::new(
                request_id,
                self.session.id(),
                priority,
                actions,
                cnonce,
                auth_key,
            ),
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
///
/// Some firmware emits valid JSON around non-UTF-8 bytes, so the body is
/// decoded with replacement characters (`client.py:270-272`).
pub(crate) fn decode_reply(body: &[u8]) -> Result<Value, ApiError> {
    parse_reply(&String::from_utf8_lossy(body))
}

/// Parse one JSON reply.
fn parse_reply(text: &str) -> Result<Value, ApiError> {
    serde_json::from_str(text).map_err(|error| ApiError::Protocol(error.to_string()))
}

#[cfg(test)]
mod tests;

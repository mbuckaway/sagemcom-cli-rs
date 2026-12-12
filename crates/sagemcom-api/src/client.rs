// SPDX-License-Identifier: MIT

//! Provide the client for `login`, `logout`, legacy reads and REST requests.

use std::fmt;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::action::{
    self, Action, ActionOutcome, Envelope, EnvelopeBody, SPEED_TEST_XPATH, WireAction,
};
use crate::auth::{self, API_ENDPOINT, EncryptionMethod};
use crate::errors::{
    ApiError, XMO_AUTHENTICATION_ERR, XMO_OK_DESCRIPTION, XMO_REQUEST_ACTION_ERR,
    XMO_REQUEST_NO_ERR, from_error_description, from_legacy_status, from_rest_status,
    from_transport, is_session_error,
};
use crate::models::{self, Device, DeviceInfo, PortMapping, SpeedTestResult, WanStatus};
use crate::rate_limit::RateLimited;
use crate::retry::{self, RetryPolicy, TokioClock};
use crate::session::{ApiMode, Session, SessionState};
use crate::transport::{
    COOKIE_HEADER, HttpRequest, SET_COOKIE_HEADER, Transport, parse_json_lenient,
};

/// Set the default minimum spacing between two modem API requests: 500 ms.
pub const DEFAULT_MIN_REQUEST_INTERVAL: Duration = Duration::from_millis(500);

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
    /// Select the digest used to sign each request.
    pub authentication_method: EncryptionMethod,
    /// Select the active API family: legacy `/cgi/json-req`, REST `/api/v1`,
    /// or `Auto` to try legacy first and fall back to REST.
    pub api_mode: ApiMode,
    /// Set the minimum spacing between two modem API requests.
    ///
    /// Every request waits until at least this long after the previous request
    /// was admitted, including retries and the log download. The default is
    /// [`DEFAULT_MIN_REQUEST_INTERVAL`]; [`Duration::ZERO`] disables the limit.
    pub min_request_interval: Duration,
}

impl fmt::Debug for ClientConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClientConfig")
            .field("host", &self.host)
            .field("user", &self.user)
            .field("password", &"<redacted>")
            .field("saltrouter_compat", &self.saltrouter_compat)
            .field("authentication_method", &self.authentication_method)
            .field("api_mode", &self.api_mode)
            .field("min_request_interval", &self.min_request_interval)
            .finish()
    }
}

/// Hold one decoded REST reply.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RestBody {
    /// Hold a JSON reply (`client.py:384-391`).
    Json(Value),
    /// Hold a non-JSON 200 reply body.
    Text(String),
    /// Hold the empty reply of a 204.
    Empty,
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
    /// Hold the transport under the API-wide request limiter.
    transport: RateLimited<T>,
    config: ClientConfig,
    session: Session,
    nonce: Box<dyn NonceSource>,
    clock: TokioClock,
    /// Select the digest used to sign each request; the probe updates it.
    authentication_method: EncryptionMethod,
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
    ///
    /// The active mode starts as the configured mode, except that `AUTO` starts
    /// on the legacy API and falls back later (`client.py:90`).
    pub fn new(transport: T, config: ClientConfig, nonce: impl NonceSource + 'static) -> Self {
        let authentication_method = config.authentication_method;
        let mut session = Session::default();
        let mode = match config.api_mode {
            ApiMode::Auto | ApiMode::Legacy => ApiMode::Legacy,
            ApiMode::Rest => ApiMode::Rest,
        };
        session.set_mode(mode);
        let min_request_interval = config.min_request_interval;
        Self {
            transport: RateLimited::new(transport, min_request_interval),
            config,
            session,
            nonce: Box::new(nonce),
            clock: TokioClock,
            authentication_method,
        }
    }

    /// Return the API mode that is currently active.
    #[must_use]
    pub fn active_api_mode(&self) -> ApiMode {
        self.session.mode()
    }

    /// Return the legacy session fields that the CLI cache persists.
    #[must_use]
    pub fn session_state(&self) -> SessionState {
        SessionState {
            session_id: self.session.id(),
            nonce: self.session.nonce().to_owned(),
            request_id: self.session.request_id(),
        }
    }

    /// Restore a session saved by [`Self::session_state`].
    ///
    /// The restored session uses the legacy API, because the cache stores only
    /// the legacy session id, the server nonce and the request counter.
    pub fn restore_session(&mut self, state: SessionState) {
        self.session.set_mode(ApiMode::Legacy);
        self.session.restore(state);
    }

    /// Discard a restored or active session so the next login starts clean.
    ///
    /// The CLI calls this before an explicit `login`: a cached session is stale
    /// after a modem reboot, and a login request that still carries it is
    /// rejected (`XMO_INVALID_SESSION_ERR`).
    pub fn forget_session(&mut self) {
        self.session = crate::session::Session::default();
    }

    /// Return whether a positive legacy session id is present.
    ///
    /// A logout clears the session to the `-1` sentinel (`client.py:583-585`),
    /// which is not a logged-in session, so the test is `id > 0`. The predicate
    /// is legacy-only: a REST session is tracked by its cookies, not by this
    /// session id.
    #[must_use]
    pub fn is_logged_in(&self) -> bool {
        self.session.id() > 0
    }

    /// Return the base URL with the oracle's default scheme.
    ///
    /// A host that starts with `http://` or `https://` is used as given; a bare
    /// host gains the `http://` scheme (`client.py:94`).
    #[must_use]
    pub fn base_url(&self) -> String {
        base_url(&self.config.host)
    }

    /// Log in with the configured API family (`client.py:555-573`).
    ///
    /// The legacy mode sends the `logIn` action. The REST mode posts
    /// `/api/v1/login`. `AUTO` tries the legacy `logIn` first and falls back to
    /// REST only when the failure indicates a REST-only firmware. When REST
    /// also fails, the active mode returns to legacy.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::LoginTimeout`] when the legacy login request times
    /// out. Return [`ApiError::Authentication`] when REST rejects the
    /// credentials. Return [`ApiError`] for any other HTTP status, reply
    /// error, transport failure, undecodable reply, or reply without a
    /// session id or nonce.
    pub async fn login(&mut self) -> Result<(), ApiError> {
        match self.config.api_mode {
            ApiMode::Legacy => {
                self.session.set_mode(ApiMode::Legacy);
                self.legacy_login().await
            }
            ApiMode::Rest => self.rest_login().await,
            ApiMode::Auto => {
                self.session.set_mode(ApiMode::Legacy);
                match self.legacy_login().await {
                    Ok(()) => Ok(()),
                    Err(error) if should_fallback_to_rest(&error) => {
                        self.fallback_to_rest_login(error).await
                    }
                    Err(error) => Err(error),
                }
            }
        }
    }

    /// Send one legacy `logIn` and store the session it returns.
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
    async fn legacy_login(&mut self) -> Result<(), ApiError> {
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

    /// Probe the firmware for the encryption method it accepts.
    ///
    /// The oracle walks `MD5`, `MD5_NONCE` and `SHA512` in order, never
    /// `NONE`, and stops at the first successful `logIn` (`client.py:594-640`).
    /// Only a client configured for REST answers `NONE` without a request;
    /// `AUTO` switches back to legacy before probing, even when it previously
    /// fell back to REST (`client.py:602,610-613`). A lockout reply stops the
    /// probe because extending it is harmful; any other failure propagates
    /// unchanged, except that `AUTO` falls back to REST when the failure
    /// indicates a REST-only firmware. The successful probe's session is then
    /// cleared so the caller logs in again with the detected method. When no
    /// method matches, the caller's id, nonce, cookies and request counter are
    /// restored, leaving only the `AUTO` mode switch to legacy in place.
    ///
    /// # Errors
    ///
    /// Return the first [`ApiError`] that is neither an authentication failure
    /// nor a login timeout, including a failed `AUTO` fallback.
    pub async fn detect_encryption_method(&mut self) -> Result<Option<EncryptionMethod>, ApiError> {
        if self.config.api_mode == ApiMode::Rest {
            return Ok(Some(EncryptionMethod::None));
        }
        if self.config.api_mode == ApiMode::Auto {
            self.session.set_mode(ApiMode::Legacy);
        }
        let probe_session = self.session.clone();
        for method in [
            EncryptionMethod::Md5,
            EncryptionMethod::Md5Nonce,
            EncryptionMethod::Sha512,
        ] {
            self.authentication_method = method;
            match self.legacy_login().await {
                Ok(()) => {
                    self.session.reset_after_login_probe();
                    return Ok(Some(method));
                }
                Err(ApiError::Authentication(_) | ApiError::LoginTimeout) => {}
                Err(error) => return self.probe_fallback(error).await,
            }
        }
        // No method matched: a failed probe must not consume the caller's id,
        // nonce or request counter.
        self.session = probe_session;
        Ok(None)
    }

    /// Handle a probe failure, falling back to REST in `AUTO` mode.
    ///
    /// A failure that does not indicate a REST-only firmware propagates
    /// unchanged. A successful fallback logs out the REST session and reports
    /// `NONE`; a failed fallback propagates its error.
    async fn probe_fallback(
        &mut self,
        error: ApiError,
    ) -> Result<Option<EncryptionMethod>, ApiError> {
        if self.config.api_mode != ApiMode::Auto || !should_fallback_to_rest(&error) {
            return Err(error);
        }
        self.fallback_to_rest_login(error).await?;
        self.authentication_method = EncryptionMethod::None;
        // A REST-only firmware has logged in; a failed logout must not turn a
        // successful detection into an error.
        if self.logout().await.is_err() {
            // Best-effort logout: the detection result already stands.
        }
        Ok(Some(EncryptionMethod::None))
    }

    /// Log in over REST (`client.py:404-414`).
    ///
    /// The mode switches to REST before the request, then the form carries
    /// `login` and `password`. A 401 or 403 becomes
    /// [`ApiError::Authentication`]; every other failure propagates.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::Authentication`] when REST rejects the credentials.
    /// Return [`ApiError`] for any other HTTP status, a transport failure, or
    /// a reply error.
    async fn rest_login(&mut self) -> Result<(), ApiError> {
        self.session.set_mode(ApiMode::Rest);
        let form = vec![
            ("login".to_owned(), self.config.user.clone()),
            ("password".to_owned(), self.config.password.clone()),
        ];
        match self
            .rest_request(reqwest::Method::POST, REST_LOGIN_PATH, form)
            .await
        {
            Ok(_) => Ok(()),
            Err(ApiError::Unauthorized(text)) => Err(ApiError::Authentication(text)),
            Err(error) => Err(error),
        }
    }

    /// Fall back to the REST login after a legacy failure (`client.py:416-427`).
    ///
    /// The active mode becomes REST. A successful REST login leaves it there.
    /// A REST authentication failure returns that error and restores legacy.
    /// Every other REST failure restores legacy and returns the original
    /// legacy error, because a host without a REST endpoint is a legacy host.
    ///
    /// # Errors
    ///
    /// Return the REST [`ApiError::Authentication`] on rejected credentials, or
    /// `legacy_error` for any other REST failure.
    async fn fallback_to_rest_login(&mut self, legacy_error: ApiError) -> Result<(), ApiError> {
        self.session.set_mode(ApiMode::Rest);
        match self.rest_login().await {
            Ok(()) => Ok(()),
            Err(ApiError::Authentication(text)) => {
                self.session.set_mode(ApiMode::Legacy);
                Err(ApiError::Authentication(text))
            }
            Err(_) => {
                self.session.set_mode(ApiMode::Legacy);
                Err(legacy_error)
            }
        }
    }

    /// Log out over REST (`client.py:575-585`).
    ///
    /// The form carries one empty `_` field. The session, including its
    /// cookies, clears only after the request succeeds.
    ///
    /// # Errors
    ///
    /// Return [`ApiError`] for a non-success HTTP status or a transport
    /// failure.
    async fn rest_logout(&mut self) -> Result<(), ApiError> {
        self.rest_request(
            reqwest::Method::POST,
            REST_LOGOUT_PATH,
            vec![("_".to_owned(), String::new())],
        )
        .await?;
        self.session.reset_after_logout();
        Ok(())
    }

    /// Log out with the active API family (`client.py:575-585`).
    ///
    /// REST posts `/api/v1/logout`; legacy sends the `logOut` action. A legacy
    /// session that is not logged in returns `Ok(())` without sending a
    /// request (`client.py:237-243`). The session clears only after a request
    /// succeeds.
    ///
    /// # Errors
    ///
    /// Return [`ApiError`] for an HTTP status, a reply error, a transport
    /// failure, or an undecodable reply.
    pub async fn logout(&mut self) -> Result<(), ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return self.rest_logout().await;
        }
        if !self.is_logged_in() {
            return Ok(());
        }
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

    /// Return the value of one xpath expression.
    ///
    /// The extracted value passes through the pinned pyhumps `decamelize`
    /// walk before it returns (`client.py:228`): every object key becomes
    /// `snake_case` at any depth, a top-level string value is renamed, and a
    /// scalar nested inside an object or array is untouched. The envelope
    /// around the value is outside the walk. A present callback without a
    /// `parameters.value` reads as [`Value::Null`], matching the oracle's
    /// `KeyError`-to-`None` conversion (`client.py:217-224`).
    ///
    /// This is the oracle's one-entry form of
    /// [`Self::get_values_by_xpaths`] (`client.py:642-651`), so it inherits the
    /// same one-re-login retry layer.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::NotSupportedInRest`] when REST is active, because
    /// the oracle's `__ensure_legacy_api` rejects a legacy-only method
    /// (`client.py:587-592`). Return [`ApiError`] for an HTTP status, a reply
    /// error, a transport failure, an undecodable reply, or a failed re-login.
    pub async fn get_value_by_xpath(&mut self, xpath: &str) -> Result<Value, ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return Err(ApiError::NotSupportedInRest(
                "get_value_by_xpath is not available with REST API mode".to_owned(),
            ));
        }
        let xpaths = [("value".to_owned(), xpath.to_owned())];
        let values = self.get_values_by_xpaths(&xpaths, None, false).await?;
        Ok(values
            .into_iter()
            .next()
            .map_or(Value::Null, |(_, value)| value))
    }

    /// Return the values of several xpath expressions
    /// (`client.py:664-688`).
    ///
    /// Each `(key, xpath)` pair emits one `getValue` action in input order, and
    /// the request builder numbers the actions by that position. The result
    /// repeats the input order, so the caller can destructure without a map.
    /// An action without a callback (an unknown path suppressed by
    /// `ignore_unknown_paths`) reads as [`Value::Null`].
    ///
    /// Every extracted value is decamelized with the pinned pyhumps walker
    /// before it returns (`client.py:228`): object keys are `snake_case` at
    /// every depth, a top-level string value is renamed, and a scalar nested
    /// inside an object or array is untouched. A present callback without a
    /// `parameters.value` reads as [`Value::Null`], matching the oracle's
    /// `KeyError`-to-`None` conversion (`client.py:217-224`).
    ///
    /// The oracle's auth layer wraps this read (`client.py:653-663`): when the
    /// read fails with a re-login trigger (`Authentication`, `LoginRetry`,
    /// `LoginTimeout` or `InvalidSession`), it logs in once and retries the
    /// read once. A second failure propagates unchanged, and a successful read
    /// never logs in. The layer sits outside the transport retry loop.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::NotSupportedInRest`] when REST is active, because
    /// the oracle's `__ensure_legacy_api` rejects a legacy-only method
    /// (`client.py:587-592`). Return [`ApiError`] for an HTTP status, a reply
    /// error, a transport failure, an undecodable reply, or a failed re-login.
    #[expect(
        clippy::too_many_arguments,
        reason = "the three arguments are the oracle's xpaths, options and suppression flag"
    )]
    pub async fn get_values_by_xpaths(
        &mut self,
        xpaths: &[(String, String)],
        options: Option<Value>,
        ignore_unknown_paths: bool,
    ) -> Result<Vec<(String, Value)>, ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return Err(ApiError::NotSupportedInRest(
                "get_values_by_xpaths is not available with REST API mode".to_owned(),
            ));
        }
        match self
            .read_values(xpaths, options.as_ref(), ignore_unknown_paths)
            .await
        {
            Err(error) if error.is_relogin_trigger() => {
                self.login().await?;
                self.read_values(xpaths, options.as_ref(), ignore_unknown_paths)
                    .await
            }
            result => result,
        }
    }

    /// Perform one multi-xpath read without the auth re-login layer,
    /// decamelizing each action value.
    ///
    /// A top-level string value is renamed with `decamelize_key`, because the
    /// oracle passes the value itself to `humps.decamelize` (`client.py:228`).
    /// An object or array recurses, while a scalar nested inside one stays
    /// untouched, matching `_process_keys`.
    #[expect(
        clippy::too_many_arguments,
        reason = "the read forwards the caller's xpaths, options and suppression flag"
    )]
    async fn read_values(
        &mut self,
        xpaths: &[(String, String)],
        options: Option<&Value>,
        ignore_unknown_paths: bool,
    ) -> Result<Vec<(String, Value)>, ApiError> {
        let actions = xpaths
            .iter()
            .map(|(_, xpath)| WireAction::get_value_with_options(xpath, options))
            .collect();
        let reply = self
            .send(
                actions,
                SendOptions {
                    priority: false,
                    ignore_unknown_paths,
                    policy: RetryPolicy::Full,
                },
            )
            .await?;
        Ok(xpaths
            .iter()
            .enumerate()
            .map(|(index, (key, _))| {
                let mut value = action_value(&reply, index);
                decamelize_action_value(&mut value);
                (key.clone(), value)
            })
            .collect())
    }

    /// Set several xpath values in one legacy request (`client.py:699-730`).
    ///
    /// Each `(xpath, value)` pair emits one `setValue` action in input order,
    /// and the request builder numbers the actions by that position. The
    /// value is coerced by `python_str`, and the decoded reply returns
    /// unchanged.
    ///
    /// The oracle's auth layer wraps this write (`client.py:699-709`): when the
    /// write fails with a re-login trigger (`Authentication`, `LoginRetry`,
    /// `LoginTimeout` or `InvalidSession`), it logs in once and retries the
    /// write once. A second failure propagates unchanged, and a successful
    /// write never logs in. The layer sits outside the transport retry loop.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::NotSupportedInRest`] when REST is active, because
    /// the oracle's `__ensure_legacy_api` rejects a legacy-only method
    /// (`client.py:587-592`). Return [`ApiError`] for an HTTP status, a reply
    /// error, a transport failure, an undecodable reply, or a failed re-login.
    pub async fn set_values_by_xpaths(
        &mut self,
        xpaths: &[(String, Value)],
        options: Option<Value>,
    ) -> Result<Value, ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return Err(ApiError::NotSupportedInRest(
                "set_values_by_xpaths is not available with REST API mode".to_owned(),
            ));
        }
        match self.write_values(xpaths, options.as_ref()).await {
            Err(error) if error.is_relogin_trigger() => {
                self.login().await?;
                self.write_values(xpaths, options.as_ref()).await
            }
            result => result,
        }
    }

    /// Perform one multi-xpath write without the auth re-login layer.
    async fn write_values(
        &mut self,
        xpaths: &[(String, Value)],
        options: Option<&Value>,
    ) -> Result<Value, ApiError> {
        let actions = xpaths
            .iter()
            .map(|(xpath, value)| {
                WireAction::set_value_with_options(xpath, &python_str(value), options)
            })
            .collect();
        self.send(
            actions,
            SendOptions {
                priority: false,
                ignore_unknown_paths: false,
                policy: RetryPolicy::Full,
            },
        )
        .await
    }

    /// Set one xpath value (`client.py:690-697`).
    ///
    /// This is the oracle's one-entry form of
    /// [`Self::set_values_by_xpaths`], so it inherits the same one-re-login
    /// retry layer.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::NotSupportedInRest`] when REST is active. Return
    /// [`ApiError`] for an HTTP status, a reply error, a transport failure, an
    /// undecodable reply, or a failed re-login.
    pub async fn set_value_by_xpath(
        &mut self,
        xpath: &str,
        value: &Value,
    ) -> Result<Value, ApiError> {
        let xpaths = [(xpath.to_owned(), value.clone())];
        self.set_values_by_xpaths(&xpaths, None).await
    }

    /// Retrieve the router's device information (`client.py:743-792`).
    ///
    /// The REST mode reads `/api/v1/device` and maps the first entry's
    /// `device` object explicitly. The legacy mode reads the aggregate
    /// `Device/DeviceInfo`; a firmware without that aggregate falls back to
    /// the six leaves in one request, suppressing unknown paths. The MAC is
    /// required only on the fallback path: the model keeps it optional, and
    /// the REST branch accepts its absence.
    ///
    /// The oracle decorates this read with the one-re-login auth layer
    /// (`client.py:732-742`): a re-login trigger logs in once and retries the
    /// read once.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::Unknown`] for a REST reply that is not the expected
    /// JSON shape. Return [`ApiError::UnknownPath`] when the fallback read has
    /// no MAC address. Return [`ApiError::Protocol`] for a legacy reply whose
    /// `device_info` is missing or does not deserialize. Return [`ApiError`]
    /// for any request, HTTP status or re-login failure.
    pub async fn get_device_info(&mut self) -> Result<DeviceInfo, ApiError> {
        match self.read_device_info().await {
            Err(error) if error.is_relogin_trigger() => {
                self.login().await?;
                self.read_device_info().await
            }
            result => result,
        }
    }

    /// Perform one device-info read without the auth re-login layer.
    async fn read_device_info(&mut self) -> Result<DeviceInfo, ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return self.rest_device_info().await;
        }
        match self.get_value_by_xpath(DEVICE_INFO_XPATH).await {
            Ok(value) => device_info_from_aggregate(value),
            Err(ApiError::UnknownPath(_)) => self.device_info_fallback().await,
            Err(error) => Err(error),
        }
    }

    /// Read `/api/v1/device` and map its `device` object (`client.py:745-768`).
    async fn rest_device_info(&mut self) -> Result<DeviceInfo, ApiError> {
        let body = self
            .rest_request(reqwest::Method::GET, REST_DEVICE_PATH, Vec::new())
            .await?;
        let RestBody::Json(data) = body else {
            return Err(ApiError::Unknown(INVALID_DEVICE_RESPONSE.to_owned()));
        };
        let Some(device) = data
            .as_array()
            .and_then(|entries| entries.first())
            .and_then(|entry| entry.get("device"))
            .filter(|value| value.is_object())
        else {
            return Err(ApiError::Unknown(INVALID_DEVICE_RESPONSE.to_owned()));
        };
        let text = |key: &str| device.get(key).and_then(Value::as_str).map(str::to_owned);
        let model = device
            .get("modelname")
            .filter(|value| !value.is_null())
            .cloned();
        Ok(DeviceInfo {
            mac_address: text("wan_mac_address"),
            serial_number: text("serialnumber"),
            model_name: model.clone(),
            model_number: model,
            product_class: text("modelname"),
            software_version: device
                .pointer("/running/version")
                .and_then(Value::as_str)
                .map(str::to_owned),
            hardware_version: text("hardware_version"),
            manufacturer: Some(Value::String(DEVICE_INFO_MANUFACTURER.to_owned())),
            up_time: device.get("uptime").and_then(Value::as_i64),
            first_use_date: text("firstusedate"),
            reboot_count: device.get("numberofboots").and_then(Value::as_i64),
            ..DeviceInfo::default()
        })
    }

    /// Read the six legacy leaves when the aggregate path is missing.
    ///
    /// The oracle checks the MAC only here (`client.py:788-790`), because the
    /// gateway identity cannot be optional on a firmware that lacks the
    /// aggregate object.
    async fn device_info_fallback(&mut self) -> Result<DeviceInfo, ApiError> {
        let xpaths = DEVICE_INFO_FALLBACK_PATHS
            .iter()
            .map(|(key, xpath)| ((*key).to_owned(), (*xpath).to_owned()))
            .collect::<Vec<_>>();
        let values = self.get_values_by_xpaths(&xpaths, None, true).await?;
        let mut object = Map::with_capacity(values.len() + 1);
        for (key, value) in values {
            object.insert(key, value);
        }
        object.insert(
            "manufacturer".to_owned(),
            Value::String(DEVICE_INFO_MANUFACTURER.to_owned()),
        );
        if object.get("mac_address").is_none_or(Value::is_null) {
            return Err(ApiError::UnknownPath(format!(
                "{DEVICE_INFO_MAC_XPATH} is not available"
            )));
        }
        serde_json::from_value(Value::Object(object))
            .map_err(|error| ApiError::Protocol(error.to_string()))
    }

    /// Retrieve the hosts connected to the router (`client.py:805-834`).
    ///
    /// The REST mode reads `/api/v1/home` and maps its `wirelessListDevice`
    /// and `ethernetListDevice` lists; a home endpoint that is missing or
    /// carries no host lists falls back to `/api/v1/hosts`
    /// (`client.py:807-825`).
    ///
    /// The legacy mode reads `Device/Hosts/Hosts` with the interface
    /// capability flag and deserializes the walked list into [`Device`]. The
    /// `only_active` flag keeps the rows whose `active` field is exactly
    /// `true` (`client.py:830-832`).
    ///
    /// The oracle decorates this read with the one-re-login auth layer
    /// (`client.py:794-804`): a re-login trigger logs in once and retries the
    /// read once.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::Unknown`] when the hosts fallback is not the
    /// expected JSON shape. Return [`ApiError::Protocol`] when a legacy reply
    /// value is not a list of hosts. Return [`ApiError`] for any request, HTTP
    /// status or re-login failure.
    pub async fn get_hosts(&mut self, only_active: bool) -> Result<Vec<Device>, ApiError> {
        match self.read_hosts(only_active).await {
            Err(error) if error.is_relogin_trigger() => {
                self.login().await?;
                self.read_hosts(only_active).await
            }
            result => result,
        }
    }

    /// Perform one hosts read without the auth re-login layer.
    async fn read_hosts(&mut self, only_active: bool) -> Result<Vec<Device>, ApiError> {
        let devices = if self.session.mode() == ApiMode::Rest {
            self.rest_hosts().await?
        } else {
            let xpaths = [("hosts".to_owned(), HOSTS_XPATH.to_owned())];
            let options = serde_json::json!({"capability-flags": {"interface": true}});
            let values = self
                .get_values_by_xpaths(&xpaths, Some(options), false)
                .await?;
            let value = values
                .into_iter()
                .next()
                .map_or(Value::Null, |(_, value)| value);
            serde_json::from_value(value).map_err(|error| ApiError::Protocol(error.to_string()))?
        };
        if only_active {
            return Ok(devices
                .into_iter()
                .filter(|device| device.active == Some(true))
                .collect());
        }
        Ok(devices)
    }

    /// Read `/api/v1/home`, falling back to `/api/v1/hosts`
    /// (`client.py:807-825`).
    ///
    /// An unsupported home endpoint or a home reply without host lists falls
    /// through to the hosts read. Any other failure propagates unchanged.
    async fn rest_hosts(&mut self) -> Result<Vec<Device>, ApiError> {
        let home = self
            .rest_request(reqwest::Method::GET, REST_HOME_PATH, Vec::new())
            .await;
        match home {
            Ok(RestBody::Json(data)) => {
                if let Some(devices) = extract_rest_home_hosts(&data) {
                    return Ok(devices);
                }
            }
            Ok(RestBody::Empty | RestBody::Text(_)) => {}
            Err(error) if is_unsupported_rest_endpoint(&error, REST_HOME_PATH) => {}
            Err(error) => return Err(error),
        }
        match self
            .rest_request(reqwest::Method::GET, REST_HOSTS_PATH, Vec::new())
            .await?
        {
            RestBody::Json(data) => extract_rest_hosts(&data),
            RestBody::Empty | RestBody::Text(_) => {
                Err(ApiError::Unknown(INVALID_HOSTS_RESPONSE.to_owned()))
            }
        }
    }

    /// Retrieve the configured port mappings (`client.py:847-853`).
    ///
    /// This read is legacy-only: the oracle's `__ensure_legacy_api` rejects it
    /// in REST mode (`client.py:587-592`). The walked value is a list of
    /// mappings, deserialized into [`PortMapping`].
    ///
    /// The oracle decorates this read with the one-re-login auth layer
    /// (`client.py:836-846`): a re-login trigger logs in once and retries the
    /// read once.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::NotSupportedInRest`] when REST is active. Return
    /// [`ApiError::Protocol`] when the value is not a list of mappings with a
    /// `uid` and an `enable` field. Return [`ApiError`] for any request, HTTP
    /// status or re-login failure.
    pub async fn get_port_mappings(&mut self) -> Result<Vec<PortMapping>, ApiError> {
        match self.read_port_mappings().await {
            Err(error) if error.is_relogin_trigger() => {
                self.login().await?;
                self.read_port_mappings().await
            }
            result => result,
        }
    }

    /// Perform one port-mapping read without the auth re-login layer.
    async fn read_port_mappings(&mut self) -> Result<Vec<PortMapping>, ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return Err(ApiError::NotSupportedInRest(
                "get_port_mappings is not available with REST API mode".to_owned(),
            ));
        }
        let value = self.get_value_by_xpath(PORT_MAPPINGS_XPATH).await?;
        serde_json::from_value(value).map_err(|error| ApiError::Protocol(error.to_string()))
    }

    /// Reboot the router (`client.py:882-897`).
    ///
    /// The REST mode posts `/api/v1/device/reboot` with an empty form and maps
    /// the reply: a 204 reads as [`Value::Null`], a JSON reply as its value,
    /// and a text reply as a string. The legacy mode sends one `reboot` action
    /// on `Device` with `source` set to `GUI`, then extracts and decamelizes
    /// the reply value.
    ///
    /// Both modes use `RetryPolicy::ConnectorOnly`, because a reboot is not
    /// idempotent: a failure after send has an unknown outcome, so a resend
    /// could reboot the router twice (`client.py:241-251`, RD-4).
    ///
    /// # Errors
    ///
    /// Return [`ApiError`] for an HTTP status, a reply error, a transport
    /// failure, or an undecodable reply.
    pub async fn reboot(&mut self) -> Result<Value, ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return Ok(
                match self
                    .rest_send(
                        reqwest::Method::POST,
                        REST_REBOOT_PATH,
                        Vec::new(),
                        RetryPolicy::ConnectorOnly,
                    )
                    .await?
                {
                    RestBody::Empty => Value::Null,
                    RestBody::Json(value) => value,
                    RestBody::Text(text) => Value::String(text),
                },
            );
        }
        let reply = self
            .send(
                vec![WireAction::reboot()],
                SendOptions {
                    priority: false,
                    ignore_unknown_paths: false,
                    policy: RetryPolicy::ConnectorOnly,
                },
            )
            .await?;
        let mut value = action_value(&reply, 0);
        decamelize_action_value(&mut value);
        Ok(value)
    }

    /// Run a speed test on the router (`client.py:899-909`).
    ///
    /// The legacy mode sends one `speedTestClient` action on
    /// `SPEED_TEST_XPATH` and returns the raw reply [`Value`] without
    /// decamelizing it, matching the oracle. The action uses
    /// `RetryPolicy::ConnectorOnly`, the oracle's
    /// `idempotent=False` policy (`client.py:241-251`), so a failure after
    /// send is never retried.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::NotSupportedInRest`] when REST is active. The oracle
    /// does not guard this action, but no REST oracle or hardware exists, so
    /// the target refuses the call instead of sending a legacy request
    /// (typed divergence). Return [`ApiError`] for an HTTP status, a reply
    /// error or a transport failure.
    pub async fn run_speed_test(&mut self, block_traffic: bool) -> Result<Value, ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return Err(ApiError::NotSupportedInRest(
                "run_speed_test is not available with REST API mode".to_owned(),
            ));
        }
        self.send(
            vec![WireAction::speed_test_client(block_traffic)],
            SendOptions {
                priority: false,
                ignore_unknown_paths: false,
                policy: RetryPolicy::ConnectorOnly,
            },
        )
        .await
    }

    /// Read the router's speed-test history (`client.py:911-926`).
    ///
    /// Read `SPEED_TEST_XPATH` through [`Self::get_value_by_xpath`], take
    /// `speed_test.history` from the walked value, and parse it into
    /// [`SpeedTestResult`] rows. A null or empty history yields no rows.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::NotSupportedInRest`] when REST is active. Return
    /// [`ApiError::Protocol`] when the reply has no `speed_test` or no
    /// `history` key, or when a history column cannot be parsed. The oracle
    /// raises an uncaught `KeyError` for the missing keys; the target returns
    /// a typed error (divergence). Return [`ApiError`] for any request,
    /// HTTP status or re-login failure of the read.
    pub async fn get_speed_test_results(&mut self) -> Result<Vec<SpeedTestResult>, ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return Err(ApiError::NotSupportedInRest(
                "get_speed_test_results is not available with REST API mode".to_owned(),
            ));
        }
        let value = self.get_value_by_xpath(SPEED_TEST_XPATH).await?;
        let history = value
            .get("speed_test")
            .and_then(|speed_test| speed_test.get("history"))
            .ok_or_else(|| {
                ApiError::Protocol("speed test reply has no speed_test.history".to_owned())
            })?;
        models::parse_speed_test_history(history)
    }

    /// Read the WAN status of the `IP_DATA` interface (`cli.py:880-917`).
    ///
    /// Read `WAN_INTERFACE_XPATH` through [`Self::get_value_by_xpath`], take
    /// the walked `interface` object, and deserialize it into [`WanStatus`].
    /// Unknown leaves are dropped and every optional leaf stays `None`.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::NotSupportedInRest`] when REST is active, because no
    /// REST oracle or hardware exists (typed divergence). Return
    /// [`ApiError::Protocol`] when the reply has no `interface` object or the
    /// object does not deserialize. Return [`ApiError`] for any request, HTTP
    /// status or re-login failure of the read.
    pub async fn get_wan_status(&mut self) -> Result<WanStatus, ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return Err(ApiError::NotSupportedInRest(
                "get_wan_status is not available with REST API mode".to_owned(),
            ));
        }
        let mut value = self.get_value_by_xpath(WAN_INTERFACE_XPATH).await?;
        let interface = value
            .get_mut("interface")
            .map(Value::take)
            .ok_or_else(|| ApiError::Protocol("WAN reply has no interface".to_owned()))?;
        serde_json::from_value(interface).map_err(|error| ApiError::Protocol(error.to_string()))
    }

    /// Retrieve the system log text in two steps (`client.py:855-880`).
    ///
    /// The first step sends one `getVendorLogDownloadURI` action with
    /// `RetryPolicy::Full`. The oracle's auth layer wraps that step
    /// (`client.py:855-874`): a re-login trigger logs in once and retries the
    /// action once. The reply's `parameters.uri` names the second request.
    ///
    /// The second step sends a raw transport `GET` of `base_url(host) + uri`
    /// with no headers and no form. It is neither retried nor status-checked,
    /// matching the oracle's `session.get(...).text()`, so a non-200 body is
    /// returned unchanged (`client.py:877-880`). The URI must stay on the
    /// configured origin: a leading single `/`, no `//` prefix and no scheme.
    /// A URI that fails that check returns [`ApiError::Protocol`] before the
    /// second request, where the oracle concatenates blindly.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::NotSupportedInRest`] when REST is active. The oracle
    /// posts the legacy action even in REST mode; the target refuses the call
    /// (typed divergence). Return [`ApiError::Protocol`] when the reply has no
    /// `parameters.uri` or when the URI is not origin-relative. Return
    /// [`ApiError`] for a request, HTTP status or re-login failure of the first
    /// step, or a transport failure of the second.
    pub async fn get_logs(&mut self) -> Result<String, ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return Err(ApiError::NotSupportedInRest(
                "get_logs is not available with REST API mode".to_owned(),
            ));
        }
        let uri = match self.request_log_uri().await {
            Err(error) if error.is_relogin_trigger() => {
                self.login().await?;
                self.request_log_uri().await
            }
            result => result,
        }?;
        if !is_origin_relative_uri(&uri) {
            return Err(ApiError::Protocol(format!(
                "log download URI is not origin-relative: {uri}"
            )));
        }
        let request = HttpRequest {
            method: reqwest::Method::GET,
            url: format!("{}{uri}", base_url(&self.config.host)),
            headers: Vec::new(),
            form: Vec::new(),
        };
        let response = self
            .transport
            .execute(request)
            .await
            .map_err(|error| from_transport(&error))?;
        let body = match String::from_utf8(response.body) {
            Ok(text) => text,
            Err(error) => String::from_utf8_lossy(&error.into_bytes()).into_owned(),
        };
        Ok(body)
    }

    /// Send one `getVendorLogDownloadURI` action and return its download URI.
    async fn request_log_uri(&mut self) -> Result<String, ApiError> {
        let reply = self
            .send(
                vec![WireAction::vendor_log_download_uri()],
                SendOptions {
                    priority: false,
                    ignore_unknown_paths: false,
                    policy: RetryPolicy::Full,
                },
            )
            .await?;
        reply
            .pointer("/reply/actions/0/callbacks/0/parameters/uri")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| ApiError::Protocol("log download reply has no uri".to_owned()))
    }

    /// Advance the request counters and send one envelope.
    ///
    /// Return [`ApiError::NotSupportedInRest`] before building the envelope
    /// when REST is active, so an `AUTO` fallback during a re-login cannot send
    /// a legacy read to a REST router. The reply decode stops before
    /// [`action::check_reply`], so a caller can read a request-level error.
    async fn send_raw(
        &mut self,
        actions: Vec<WireAction>,
        options: SendOptions,
    ) -> Result<Value, ApiError> {
        if self.session.mode() == ApiMode::Rest {
            return Err(ApiError::NotSupportedInRest(
                "legacy request is not available with REST API mode".to_owned(),
            ));
        }
        let envelope = self.begin_request(actions, options.priority);
        let request = HttpRequest {
            method: reqwest::Method::POST,
            url: endpoint(&self.config.host),
            headers: Vec::new(),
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
            let body = String::from_utf8_lossy(&response.body);
            return Err(from_legacy_status(response.status, &body));
        }
        decode_reply(&response.body)
    }

    /// Send one envelope and apply the reply guard of the typed methods.
    ///
    /// The typed path keeps its behaviour: [`send_raw`](Self::send_raw) plus
    /// [`action::check_reply`].
    async fn send(
        &mut self,
        actions: Vec<WireAction>,
        options: SendOptions,
    ) -> Result<Value, ApiError> {
        let reply = self.send_raw(actions, options).await?;
        action::check_reply(&reply, &mut self.session, options.ignore_unknown_paths)?;
        Ok(reply)
    }

    /// Execute a batch of raw actions and return one outcome per sent position.
    ///
    /// The method is the legacy-only primitive behind the saltrouter client
    /// (`saltrouter_cli/client.py:245-272`). An empty batch returns no outcome
    /// and sends nothing. When the session id is 0 the client logs in first
    /// (`saltrouter_cli/client.py:187-188,253-254`). A session error resets the
    /// session, logs in once and resends once; a second session error returns
    /// its mapped error without a third send. A request-level authentication
    /// error clears the session; every other request-level error aborts the
    /// batch without outcomes. An action-level error stays in its outcome as
    /// `ok: false`.
    ///
    /// # Errors
    ///
    /// Return [`ApiError::NotSupportedInRest`] when REST is active, because
    /// the primitive is legacy-only. Return the login [`ApiError`] when the
    /// automatic login fails. Return [`ApiError::Protocol`] when
    /// `reply.actions` is missing or its length differs from the sent batch.
    /// Return [`ApiError`] for a request-level error, a missing reply
    /// description, or a transport failure.
    pub async fn execute_actions(
        &mut self,
        actions: Vec<Action>,
    ) -> Result<Vec<ActionOutcome>, ApiError> {
        if actions.is_empty() {
            return Ok(Vec::new());
        }
        if self.session.mode() == ApiMode::Rest {
            return Err(ApiError::NotSupportedInRest(
                "execute_actions is not available with REST API mode".to_owned(),
            ));
        }
        if self.session.id() == 0 {
            self.login().await?;
        }
        let wire_actions = actions.iter().map(Action::to_wire).collect::<Vec<_>>();
        let options = SendOptions {
            priority: false,
            ignore_unknown_paths: false,
            policy: RetryPolicy::None,
        };
        let reply = self.send_batch_with_relogin(&wire_actions, options).await?;
        let (code, description) = action::reply_error(&reply)?;
        if description == XMO_AUTHENTICATION_ERR {
            self.session.reset_after_invalid_session();
            return Err(from_error_description(description));
        }
        if !is_batch_success(description) {
            return Err(ApiError::Router(crate::errors::RouterError {
                description: description.to_owned(),
                code,
                xpath: wire_actions.first().and_then(|action| action.xpath.clone()),
            }));
        }
        let reply_actions = reply
            .pointer("/reply/actions")
            .and_then(Value::as_array)
            .ok_or_else(|| ApiError::Protocol("reply.actions is missing".to_owned()))?;
        if reply_actions.len() != wire_actions.len() {
            return Err(ApiError::Protocol(
                "reply.actions length does not match the sent batch".to_owned(),
            ));
        }
        Ok(wire_actions
            .iter()
            .zip(reply_actions)
            .map(|(sent, got)| action::parse_outcome(sent, got))
            .collect())
    }

    /// Send one batch and retry once after a session error.
    ///
    /// A session error clears the session, logs in again and resends the same
    /// actions once (`saltrouter_cli/client.py:255-260`). A second session
    /// error clears the session again and returns its mapped error without a
    /// third send.
    async fn send_batch_with_relogin(
        &mut self,
        wire_actions: &[WireAction],
        options: SendOptions,
    ) -> Result<Value, ApiError> {
        let mut reply = self.send_raw(wire_actions.to_vec(), options).await?;
        let (code, description) = action::reply_error(&reply)?;
        if !is_session_error(code, description) {
            return Ok(reply);
        }
        self.session.reset_after_invalid_session();
        self.login().await?;
        reply = self.send_raw(wire_actions.to_vec(), options).await?;
        let (retried_code, retried_description) = action::reply_error(&reply)?;
        if is_session_error(retried_code, retried_description) {
            self.session.reset_after_invalid_session();
            return Err(from_error_description(retried_description));
        }
        Ok(reply)
    }

    /// Read several xpath expressions in chunks of 90
    /// (`saltrouter_cli/client.py:305-314`).
    ///
    /// Each `(key, xpath)` pair emits one `getValue` action, and one
    /// [`Self::execute_actions`] call carries at most 90 actions. The result
    /// repeats the input order. An action that failed reads as `None` for its
    /// key; when `raise_on_error` is set, the first failed action returns its
    /// mapped error instead. An empty input sends nothing.
    ///
    /// # Errors
    ///
    /// Return the [`ApiError`] of a failed chunk: a request-level error, a
    /// transport failure, or, with `raise_on_error`, the first failed action's
    /// mapped description. A failed action without a description maps to
    /// [`ApiError::Unknown`].
    pub async fn get_many(
        &mut self,
        xpaths: &[(String, String)],
        raise_on_error: bool,
    ) -> Result<Vec<(String, Option<Value>)>, ApiError> {
        let mut values = Vec::with_capacity(xpaths.len());
        for chunk in xpaths.chunks(GET_MANY_CHUNK) {
            let actions = chunk
                .iter()
                .map(|(_, xpath)| Action::get_value(xpath))
                .collect();
            let outcomes = self.execute_actions(actions).await?;
            if raise_on_error && let Some(failed) = outcomes.iter().find(|outcome| !outcome.ok) {
                return Err(failed_action_error(failed));
            }
            values.extend(chunk.iter().zip(outcomes).map(|((key, _), outcome)| {
                (key.clone(), outcome.ok.then_some(outcome.value).flatten())
            }));
        }
        Ok(values)
    }

    /// Send one REST request and decode its reply (`client.py:368-402`).
    ///
    /// The cookie header is the stored REST cookie map, so a cookie set by an
    /// IP literal is replayed. Every `Set-Cookie` header of the reply is
    /// absorbed when REST is active. The request uses the `Full` retry policy,
    /// exactly like the oracle's decorated `__rest_request`. A 200 reply
    /// decodes as JSON only when its content type names JSON; otherwise, or
    /// when the JSON does not parse, the body returns as text
    /// (`client.py:384-391`).
    ///
    /// # Errors
    ///
    /// Return [`ApiError::Unauthorized`] for 401/403,
    /// [`ApiError::UnsupportedHost`] for 404, [`ApiError::BadRequest`] for
    /// 400, and [`ApiError::Unknown`] for any other non-success status, each
    /// carrying the lossy reply body. Return [`ApiError`] for a transport
    /// failure.
    #[expect(
        clippy::too_many_arguments,
        reason = "method, path and form are the oracle's three REST arguments"
    )]
    pub(crate) async fn rest_request(
        &mut self,
        method: reqwest::Method,
        path: &str,
        form: Vec<(String, String)>,
    ) -> Result<RestBody, ApiError> {
        self.rest_send(method, path, form, RetryPolicy::Full).await
    }

    /// Send one REST request under `policy` and decode its reply.
    ///
    /// Share the cookie replay, the `Set-Cookie` absorption and the 200
    /// decoder with [`Self::rest_request`]. The caller selects the retry
    /// policy.
    ///
    /// # Errors
    ///
    /// Return the same [`ApiError`] as [`Self::rest_request`].
    #[expect(
        clippy::too_many_arguments,
        reason = "method, path, form and policy are the request and its retry choice"
    )]
    async fn rest_send(
        &mut self,
        method: reqwest::Method,
        path: &str,
        form: Vec<(String, String)>,
        policy: RetryPolicy,
    ) -> Result<RestBody, ApiError> {
        let mut headers = Vec::new();
        if let Some(cookie) = self.session.cookies().header() {
            headers.push((COOKIE_HEADER.to_owned(), cookie));
        }
        let request = HttpRequest {
            method,
            url: format!("{}{path}", base_url(&self.config.host)),
            headers,
            form,
        };
        let response = retry::run(policy, &self.clock, || {
            self.transport.execute(request.clone())
        })
        .await
        .map_err(|error| from_transport(&error))?;
        let set_cookie = response
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(SET_COOKIE_HEADER))
            .map(|(_, value)| value.as_str())
            .collect::<Vec<_>>();
        if !set_cookie.is_empty() {
            self.session.absorb_cookies(&set_cookie);
        }
        let body = String::from_utf8_lossy(&response.body).into_owned();
        match response.status {
            204 => Ok(RestBody::Empty),
            200 => Ok(decode_rest_200(&response.headers, body)),
            status => Err(from_rest_status(status, &body)),
        }
    }

    /// Build the next envelope and mutate the request id and nonce.
    fn begin_request(&mut self, actions: Vec<WireAction>, priority: bool) -> Envelope {
        let request_id = self.session.next_request_id(self.config.saltrouter_compat);
        let cnonce = self
            .nonce
            .next(auth::nonce_upper(self.config.saltrouter_compat));
        let auth_key = auth::auth_key(
            self.authentication_method,
            &self.config.user,
            &self.config.password,
            self.session.nonce(),
            request_id,
            cnonce,
        );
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

/// Coerce one JSON value to the string the oracle sends in `parameters.value`.
///
/// The oracle calls `str(value)` (`client.py:723`). Python spells a boolean
/// `True`/`False`, a null `None`, a string verbatim and an integer in digits;
/// a float goes through `repr`. The pinned `serde_json` formatter reproduces
/// Python `float.__repr__` for RT04's named corpus F1–F4 but not for every
/// float, for example `1e-7` (Rust `1e-7`, Python `1e-07`), so a float-bearing
/// set payload is semantic, not byte, exact (`docs/spikes/04-floats.md` §1).
///
/// An array or object falls back to compact [`Value`] JSON, which diverges from
/// Python's spaced `repr` (`[1, 2]`, `{'a': 1}`); no oracle surface accepts a
/// container as a set value.
#[must_use]
pub(crate) fn python_str(value: &Value) -> String {
    match value {
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Null => "None".to_owned(),
        Value::String(text) => text.clone(),
        Value::Number(_) | Value::Array(_) | Value::Object(_) => value.to_string(),
    }
}

/// Extract the value of one action from a read reply (`client.py:217-230`).
///
/// A suppressed unknown path has no callback, so it reads as [`Value::Null`].
/// A present callback without a `parameters.value` also reads as
/// [`Value::Null`], matching the oracle's `KeyError`-to-`None` conversion
/// (`client.py:217-224`).
fn action_value(reply: &Value, index: usize) -> Value {
    reply
        .pointer(&format!("/reply/actions/{index}/callbacks/0"))
        .and_then(|callback| callback.pointer("/parameters/value"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// Apply the oracle's top-level decamelize rule to one action value.
///
/// A top-level string is renamed with `decamelize_key`, because the oracle
/// passes the value itself to `humps.decamelize` (`client.py:228`). An object
/// or array recurses, while a scalar nested inside one stays untouched,
/// matching `_process_keys`.
///
/// The raw `get` path calls this so a single-xpath read keeps the same
/// `snake_case` shape as `get_value_by_xpath`.
pub fn decamelize_action_value(value: &mut Value) {
    match value {
        Value::String(text) => *text = models::decamelize_key(text),
        other => models::decamelize(other),
    }
}

/// Deserialize the aggregate `device_info` object (`client.py:770-772`).
///
/// The walker has already renamed the wire `DeviceInfo` key to `device_info`;
/// the inner object is the model's input. A reply without that key, or one
/// that does not deserialize, is a protocol error.
fn device_info_from_aggregate(value: Value) -> Result<DeviceInfo, ApiError> {
    let Value::Object(mut object) = value else {
        return Err(ApiError::Protocol(
            "Device/DeviceInfo reply is not an object".to_owned(),
        ));
    };
    let device_info = object
        .remove("device_info")
        .ok_or_else(|| ApiError::Protocol("reply has no device_info".to_owned()))?;
    serde_json::from_value(device_info).map_err(|error| ApiError::Protocol(error.to_string()))
}

/// Return the first present, non-null value of `keys` (`client.py:429-435`).
fn first_value<'map>(map: &'map Map<String, Value>, keys: &[&str]) -> Option<&'map Value> {
    keys.iter()
        .find_map(|key| map.get(*key).filter(|value| !value.is_null()))
}

/// Coerce one mixed payload boolean to the oracle's value
/// (`client.py:437-448`).
///
/// A missing value reads as `true`, as do a non-string, non-number JSON value
/// and a number other than zero. A string is true only when it spells one of
/// the oracle's five affirmative tokens.
fn to_bool(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null | Value::Array(_) | Value::Object(_)) => true,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => matches!(
            text.trim().to_lowercase().as_str(),
            "1" | "true" | "yes" | "on" | "up"
        ),
    }
}

/// Return whether a REST failure rejects one endpoint
/// (`client.py:528-542`).
///
/// A missing endpoint is unsupported. A 400 is unsupported only when its JSON
/// body names the endpoint under `exception.domain`; an undecodable body and
/// every other error are not.
fn is_unsupported_rest_endpoint(error: &ApiError, endpoint: &str) -> bool {
    match error {
        ApiError::UnsupportedHost(_) => true,
        ApiError::BadRequest(body) => serde_json::from_str::<Value>(body).is_ok_and(|payload| {
            payload
                .get("exception")
                .and_then(|details| details.get("domain"))
                .and_then(Value::as_str)
                == Some(endpoint)
        }),
        ApiError::Authentication(_)
        | ApiError::AccessRestriction(_)
        | ApiError::NonWritableParameter(_)
        | ApiError::UnknownPath(_)
        | ApiError::MaximumSessionCount
        | ApiError::LoginRetry(_)
        | ApiError::InvalidSession(_)
        | ApiError::Unauthorized(_)
        | ApiError::Unknown(_)
        | ApiError::Router(_)
        | ApiError::Connection(_)
        | ApiError::Timeout
        | ApiError::LoginTimeout
        | ApiError::Tls(_)
        | ApiError::Protocol(_)
        | ApiError::NotSupportedInRest(_) => false,
    }
}

/// Parse one `/api/v1/home` payload (`client.py:481-503`).
///
/// The payload is either the home object or a list whose first entry is the
/// home object. A payload with neither interface list carries no hosts, which
/// makes the caller fall back to `/api/v1/hosts`.
fn extract_rest_home_hosts(data: &Value) -> Option<Vec<Device>> {
    let home = match data {
        Value::Array(entries) if !entries.is_empty() => entries.first()?,
        _ => data,
    };
    let home = home.as_object()?;
    let mut hosts = Vec::new();
    let mut found = false;
    for (key, interface) in [
        ("wirelessListDevice", "wifi"),
        ("ethernetListDevice", "ethernet"),
    ] {
        let Some(Value::Array(entries)) = home.get(key) else {
            continue;
        };
        found = true;
        hosts.extend(entries.iter().filter_map(|entry| {
            entry
                .as_object()
                .map(|entry| build_rest_device(entry, Some(interface.to_owned())))
        }));
    }
    found.then_some(hosts)
}

/// Parse one `/api/v1/hosts` payload (`client.py:505-526`).
///
/// A list is read directly; an object must carry one of the oracle's six host
/// list keys. Anything else is an unknown response.
fn extract_rest_hosts(data: &Value) -> Result<Vec<Device>, ApiError> {
    let invalid = || ApiError::Unknown(INVALID_HOSTS_RESPONSE.to_owned());
    let entries: Vec<&Map<String, Value>> = match data {
        Value::Array(values) => values.iter().filter_map(Value::as_object).collect(),
        Value::Object(map) => {
            let Some(Value::Array(values)) = first_value(
                map,
                &[
                    "hosts",
                    "Hosts",
                    "list",
                    "listDevice",
                    "list_device",
                    "devices",
                ],
            ) else {
                return Err(invalid());
            };
            values.iter().filter_map(Value::as_object).collect()
        }
        _ => return Err(invalid()),
    };
    Ok(entries
        .into_iter()
        .map(|entry| build_rest_device(entry, None))
        .collect())
}

/// Map one REST host entry to a [`Device`] (`client.py:450-479`).
///
/// The field map is explicit per payload; no decamelize walk applies. The
/// interface type comes from the home list when given, otherwise it is
/// detected from the entry's first interface-ish key and normalised.
fn build_rest_device(entry: &Map<String, Value>, interface_type: Option<String>) -> Device {
    let text = |keys: &[&str]| {
        first_value(entry, keys)
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let interface_type = interface_type.or_else(|| {
        let detected = first_value(
            entry,
            &[
                "interface_type",
                "interfaceType",
                "interface",
                "connectionType",
                "connection_type",
                "type",
            ],
        )
        .and_then(Value::as_str)?;
        let normalized = detected.to_lowercase();
        Some(
            if normalized.contains("wifi")
                || normalized.contains("wireless")
                || normalized.contains("wlan")
            {
                "wifi".to_owned()
            } else if normalized.contains("ethernet")
                || normalized.contains("eth")
                || normalized.contains("lan")
            {
                "ethernet".to_owned()
            } else {
                detected.to_owned()
            },
        )
    });
    Device {
        uid: first_value(entry, &["id", "uid"]).and_then(Value::as_i64),
        phys_address: text(&["macAddress", "mac_address", "phys_address"]),
        ip_address: text(&["ipAddress", "ip_address"]),
        host_name: first_value(entry, &["hostname", "host_name", "name"]).cloned(),
        user_host_name: text(&["friendlyname", "friendly_name", "user_host_name"]),
        active: Some(to_bool(first_value(entry, &["active", "isActive"]))),
        interface_type,
        detected_device_type: text(&["devicetype", "deviceType", "detected_device_type"]),
        ..Device::default()
    }
}

/// Decode one REST 200 reply (`client.py:384-391`).
///
/// The oracle calls `response.json()`, which raises `ContentTypeError` when
/// the content type is not JSON and `JSONDecodeError` when the body does not
/// decode; both fall back to `response.text()`. An empty body is text too.
fn decode_rest_200(headers: &[(String, String)], body: String) -> RestBody {
    let is_json = headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case(CONTENT_TYPE_HEADER)
            && is_json_content_type(&value.to_ascii_lowercase())
    });
    if !is_json {
        return RestBody::Text(body);
    }
    match serde_json::from_str(&body) {
        Ok(value) => RestBody::Json(value),
        Err(_) => RestBody::Text(body),
    }
}

/// Return whether a lower-cased content type names JSON.
///
/// `application/json` covers the plain type and its parameters; a
/// structured-syntax suffix such as `application/vnd.x+json` names JSON too.
fn is_json_content_type(content_type: &str) -> bool {
    content_type.contains(JSON_CONTENT_TYPE_MARKER)
        || content_type.contains(JSON_SUFFIX_CONTENT_TYPE_MARKER)
}

/// Build the legacy endpoint URL.
///
/// A host that starts with `http://` or `https://` is used as given; a bare
/// host uses the oracle default scheme `http` (`client.py:94`).
fn endpoint(host: &str) -> String {
    format!("{}{API_ENDPOINT}", base_url(host))
}

/// Build the REST base URL without an endpoint.
///
/// The oracle builds `f"{self.protocol}://{self.host}{endpoint}"`
/// (`client.py:375`); a bare host uses the default scheme `http`.
fn base_url(host: &str) -> String {
    if host.starts_with(HTTP_SCHEME_PREFIX) || host.starts_with(HTTPS_SCHEME_PREFIX) {
        host.to_owned()
    } else {
        format!("{DEFAULT_SCHEME}://{host}")
    }
}

/// Return whether the device-supplied log URI stays on the configured origin.
///
/// The URI is appended to [`base_url`], so it must be origin-relative: a
/// leading single `/`, no `//` prefix, and no scheme. A URI such as
/// `@evil.example/x`, `//evil.example/x` or `http://evil/x` would otherwise
/// retarget the second request away from the configured host.
fn is_origin_relative_uri(uri: &str) -> bool {
    uri.starts_with('/') && !uri.starts_with("//") && !uri.contains("://")
}

/// Return whether a legacy failure indicates a REST-only firmware.
///
/// Only a missing legacy endpoint, or an unknown/bad-request reply whose text
/// carries a service-unavailable or HTML marker, triggers the fallback. An
/// authentication failure, a lockout, a login timeout or an invalid session
/// never does (`client.py:544-553`). Every [`ApiError`] variant is matched
/// explicitly, so a new variant forces a decision here.
fn should_fallback_to_rest(error: &ApiError) -> bool {
    match error {
        ApiError::UnsupportedHost(_) => true,
        ApiError::Unknown(text) | ApiError::BadRequest(text) => has_rest_only_marker(text),
        ApiError::Authentication(_)
        | ApiError::AccessRestriction(_)
        | ApiError::NonWritableParameter(_)
        | ApiError::UnknownPath(_)
        | ApiError::MaximumSessionCount
        | ApiError::LoginRetry(_)
        | ApiError::InvalidSession(_)
        | ApiError::Unauthorized(_)
        | ApiError::Router(_)
        | ApiError::Connection(_)
        | ApiError::Timeout
        | ApiError::LoginTimeout
        | ApiError::Tls(_)
        | ApiError::Protocol(_)
        | ApiError::NotSupportedInRest(_) => false,
    }
}

/// Return whether reply text names a REST-only firmware.
fn has_rest_only_marker(text: &str) -> bool {
    let content = text.to_lowercase();
    content.contains(SERVICE_UNAVAILABLE_MARKER) || content.contains(HTML_MARKER)
}

/// Set the fallback marker of a service-unavailable reply.
const SERVICE_UNAVAILABLE_MARKER: &str = "service unavailable";

/// Set the fallback marker of an HTML error page.
const HTML_MARKER: &str = "<html";

/// Set the oracle default scheme for a bare host (`client.py:94,375`).
const DEFAULT_SCHEME: &str = "http";

/// Set the explicit plain-HTTP scheme prefix.
const HTTP_SCHEME_PREFIX: &str = "http://";

/// Set the explicit HTTPS scheme prefix.
const HTTPS_SCHEME_PREFIX: &str = "https://";

/// Set the REST login path (`client.py:409`).
const REST_LOGIN_PATH: &str = "/api/v1/login";

/// Set the REST logout path (`client.py:578`).
const REST_LOGOUT_PATH: &str = "/api/v1/logout";

/// Set the REST device-info path (`client.py:746`).
const REST_DEVICE_PATH: &str = "/api/v1/device";

/// Set the REST home path (`client.py:808`).
const REST_HOME_PATH: &str = "/api/v1/home";

/// Set the REST hosts path (`client.py:819`).
const REST_HOSTS_PATH: &str = "/api/v1/hosts";

/// Set the REST reboot path (`client.py:885`).
const REST_REBOOT_PATH: &str = "/api/v1/device/reboot";

/// Set the REST hosts reply shape error (`client.py:521,524`).
const INVALID_HOSTS_RESPONSE: &str = "Invalid response from /api/v1/hosts";

/// Set the legacy hosts xpath (`client.py:827`).
const HOSTS_XPATH: &str = "Device/Hosts/Hosts";

/// Set the legacy port-mappings xpath (`client.py:850`).
const PORT_MAPPINGS_XPATH: &str = "Device/NAT/PortMappings";

/// Set the WAN `IP_DATA` interface xpath (`cli.py:892`).
const WAN_INTERFACE_XPATH: &str = r#"Device/IP/Interfaces/Interface[Alias="IP_DATA"]"#;

/// Set the legacy aggregate device-info xpath (`client.py:771`).
const DEVICE_INFO_XPATH: &str = "Device/DeviceInfo";

/// Set the legacy MAC leaf xpath (`client.py:776`).
const DEVICE_INFO_MAC_XPATH: &str = "Device/DeviceInfo/MACAddress";

/// Set the manufacturer the oracle hard-codes (`client.py:764,786`).
const DEVICE_INFO_MANUFACTURER: &str = "Sagemcom";

/// Set the REST reply shape error (`client.py:748,752`).
const INVALID_DEVICE_RESPONSE: &str = "Invalid response from /api/v1/device";

/// Set the ordered fallback leaves with their model keys (`client.py:774-782`).
///
/// `ModelNumber` fills `model_name`, and `ProductClass` fills both
/// `model_number` and `product_class`, exactly like the oracle's dict.
const DEVICE_INFO_FALLBACK_PATHS: [(&str, &str); 6] = [
    ("mac_address", DEVICE_INFO_MAC_XPATH),
    ("model_name", "Device/DeviceInfo/ModelNumber"),
    ("model_number", "Device/DeviceInfo/ProductClass"),
    ("product_class", "Device/DeviceInfo/ProductClass"),
    ("serial_number", "Device/DeviceInfo/SerialNumber"),
    ("software_version", "Device/DeviceInfo/SoftwareVersion"),
];

/// Set the HTTP content-type header name.
const CONTENT_TYPE_HEADER: &str = "content-type";

/// Set the content-type marker that selects the JSON decoder.
const JSON_CONTENT_TYPE_MARKER: &str = "application/json";

/// Set the structured-syntax suffix that also selects the JSON decoder.
const JSON_SUFFIX_CONTENT_TYPE_MARKER: &str = "+json";

/// Set the number of actions in one `get_many` request
/// (`saltrouter_cli/client.py:306`).
const GET_MANY_CHUNK: usize = 90;

/// Set the fallback error of a failed action without a description.
const GET_MANY_MISSING_DESCRIPTION: &str = "action failed without a description";

/// Map one failed action outcome to its typed error.
///
/// The oracle builds `XmoError` from the error code and description
/// (`saltrouter_cli/client.py:311-314`); the typed target maps the description
/// and falls back to [`ApiError::Unknown`] when it is absent.
fn failed_action_error(outcome: &ActionOutcome) -> ApiError {
    outcome
        .error
        .as_ref()
        .and_then(|error| error.description.as_deref())
        .map_or_else(
            || ApiError::Unknown(GET_MANY_MISSING_DESCRIPTION.to_owned()),
            from_error_description,
        )
}

/// Return whether a request-level description lets a batch map its outcomes.
///
/// The oracle maps the actions only for `XMO_REQUEST_NO_ERR` and
/// `XMO_REQUEST_ACTION_ERR`; `Ok` is the firmware variant the legacy guard also
/// accepts (`saltrouter_cli/client.py:259-260`; `client.py:267`).
fn is_batch_success(description: &str) -> bool {
    matches!(
        description,
        XMO_REQUEST_NO_ERR | XMO_OK_DESCRIPTION | XMO_REQUEST_ACTION_ERR
    )
}

/// Decode the reply body the way the oracle does.
///
/// Some firmware emits valid JSON around non-UTF-8 bytes, so the body is
/// decoded with replacement characters (`client.py:270-272`). A trailing
/// comma is tolerated through [`parse_json_lenient`] (`sr_client.py:350-358`).
pub(crate) fn decode_reply(body: &[u8]) -> Result<Value, ApiError> {
    parse_json_lenient(&String::from_utf8_lossy(body))
}

#[cfg(test)]
mod tests;

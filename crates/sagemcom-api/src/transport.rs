// SPDX-License-Identifier: MIT

//! Provide the HTTP transport seam and its reqwest implementation.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde::Serialize;

/// Name the boxed future that the [`Transport`] trait returns.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Send one HTTP request and return its status and raw body.
///
/// The trait sits at the network boundary, so a unit test replaces it with a mock.
pub trait Transport: Send + Sync {
    /// Send the request.
    ///
    /// # Errors
    ///
    /// Return [`TransportError`] when the connection, the timeout, or the TLS
    /// setup fails. A non-2xx status is a successful [`HttpResponse`].
    fn execute(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, TransportError>>;
}

/// Describe one HTTP request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// Set the request method.
    pub method: reqwest::Method,
    /// Set the absolute request URL.
    pub url: String,
    /// Set the form fields sent as `application/x-www-form-urlencoded`.
    pub form: Vec<(String, String)>,
}

/// Describe one HTTP response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// Set the numeric HTTP status.
    pub status: u16,
    /// Hold the raw response body so a non-UTF-8 reply survives.
    pub body: Vec<u8>,
}

/// Hold the legacy request envelope.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Envelope {
    /// Set the request body.
    pub request: EnvelopeBody,
}

/// Hold the legacy request body in wire order.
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
    pub cnonce: u32,
    /// Set the auth key; the wire key is `auth-key`.
    #[serde(rename = "auth-key")]
    pub auth_key: String,
}

impl std::fmt::Debug for EnvelopeBody {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EnvelopeBody")
            .field("id", &self.id)
            .field("session_id", &self.session_id)
            .field("priority", &self.priority)
            .field("actions", &self.actions)
            .field("cnonce", &self.cnonce)
            .field("auth_key", &"***")
            .finish()
    }
}

/// Hold one legacy action in wire order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WireAction {
    /// Set the action id; RE0 bakes `0` at construction.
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
    #[must_use]
    pub fn log_in(user: &str) -> Self {
        Self {
            id: 0,
            method: "logIn".to_owned(),
            xpath: None,
            parameters: Some(serde_json::json!({
                "user": user,
                "persistent": true,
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

    /// Build the oracle `getValue` action (`client.py:676-684`).
    #[must_use]
    pub fn get_value(xpath: &str) -> Self {
        Self {
            id: 0,
            method: "getValue".to_owned(),
            xpath: Some(percent_encode_xpath(xpath)),
            parameters: None,
            options: Some(serde_json::Value::Object(serde_json::Map::new())),
        }
    }
}

/// Report a transport failure.
#[derive(Debug, Clone, thiserror::Error)]
pub enum TransportError {
    /// Report that the connection failed.
    #[error("connection failed: {0}")]
    Connection(String),
    /// Report that the request exceeded the total timeout.
    #[error("request timed out")]
    Timeout,
    /// Report that the TLS configuration or trust anchor failed.
    #[error("tls error: {0}")]
    Tls(String),
}

/// Implement [`Transport`] with a `reqwest` client that uses rustls.
#[derive(Debug)]
pub struct ReqwestTransport {
    settings: TransportSettings,
    client: Result<reqwest::Client, TransportError>,
    #[cfg(test)]
    builds: AtomicUsize,
}

impl ReqwestTransport {
    /// Build a transport with a 15 s total timeout, no redirects and rustls TLS.
    ///
    /// # Errors
    ///
    /// Return [`TransportError::Tls`] when the HTTP client cannot be built.
    pub fn new() -> Result<Self, TransportError> {
        let settings = TransportSettings::default();
        let client = settings.build()?;
        Ok(Self {
            settings,
            client: Ok(client),
            #[cfg(test)]
            builds: AtomicUsize::new(1),
        })
    }

    /// Load the certificates in one PEM file as trust anchors and rebuild the client.
    ///
    /// # Errors
    ///
    /// Return [`TransportError::Tls`] when the file cannot be read, the PEM is
    /// invalid, holds no certificate, or the HTTP client cannot be built.
    pub fn with_ca_cert(mut self, path: &Path) -> Result<Self, TransportError> {
        let pem = std::fs::read(path).map_err(|error| {
            TransportError::Tls(format!("cannot read {}: {error}", path.display()))
        })?;
        let certificates = reqwest::Certificate::from_pem_bundle(&pem)
            .map_err(|error| TransportError::Tls(error.to_string()))?;
        if certificates.is_empty() {
            return Err(TransportError::Tls(
                "the PEM file holds no certificate".to_owned(),
            ));
        }
        self.settings.ca_certs = certificates;
        self.client = Ok(self.build_client()?);
        Ok(self)
    }

    /// Disable certificate verification when `on` is true.
    ///
    /// The client is rebuilt at once, so every request shares one client. A
    /// rebuild failure is reported by the next [`Transport::execute`] call.
    #[must_use]
    pub fn with_insecure(mut self, on: bool) -> Self {
        self.settings.insecure = on;
        self.client = self.build_client();
        self
    }

    /// Return the configured total request timeout.
    #[must_use]
    pub fn timeout(&self) -> Duration {
        self.settings.timeout
    }

    /// Return the number of extra PEM trust anchors loaded.
    #[must_use]
    pub fn trust_anchor_count(&self) -> usize {
        self.settings.ca_certs.len()
    }

    /// Return whether certificate verification is disabled.
    #[must_use]
    pub fn accepts_invalid_certs(&self) -> bool {
        self.settings.insecure
    }

    /// Override the timeout for a unit test.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_timeout_for_test(mut self, timeout: Duration) -> Self {
        self.settings.timeout = timeout;
        self.client = self.build_client();
        self
    }

    /// Return a copy of the stored client.
    fn client(&self) -> Result<reqwest::Client, TransportError> {
        self.client.clone()
    }

    /// Build one client from the current settings.
    fn build_client(&self) -> Result<reqwest::Client, TransportError> {
        #[cfg(test)]
        self.builds.fetch_add(1, Ordering::Relaxed);
        self.settings.build()
    }

    /// Return the number of clients built so far.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn client_build_count(&self) -> usize {
        self.builds.load(Ordering::Relaxed)
    }

    /// Send the request through the client.
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        let client = self.client()?;
        let HttpRequest { method, url, form } = request;
        let mut builder = client.request(method, url);
        let body = encode_form(&form);
        if !body.is_empty() {
            builder = builder
                .header(reqwest::header::CONTENT_TYPE, FORM_CONTENT_TYPE)
                .body(body);
        }
        let response = builder
            .send()
            .await
            .map_err(|error| map_reqwest_error(&error))?;
        let status = response.status().as_u16();
        let body = response
            .bytes()
            .await
            .map_err(|error| map_reqwest_error(&error))?
            .to_vec();
        Ok(HttpResponse { status, body })
    }
}

impl Transport for ReqwestTransport {
    fn execute(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, TransportError>> {
        Box::pin(async move { self.send(request).await })
    }
}

/// Hold the client settings so a builder can rebuild the client.
#[derive(Debug)]
struct TransportSettings {
    timeout: Duration,
    ca_certs: Vec<reqwest::Certificate>,
    insecure: bool,
}

impl Default for TransportSettings {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_TIMEOUT,
            ca_certs: Vec::new(),
            insecure: false,
        }
    }
}

impl TransportSettings {
    /// Build a `reqwest` client from the settings.
    fn build(&self) -> Result<reqwest::Client, TransportError> {
        let mut builder = reqwest::Client::builder()
            .timeout(self.timeout)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(USER_AGENT)
            .no_proxy()
            .danger_accept_invalid_certs(self.insecure);
        for certificate in &self.ca_certs {
            builder = builder.add_root_certificate(certificate.clone());
        }
        builder
            .build()
            .map_err(|error| TransportError::Tls(error.to_string()))
    }
}

/// Map a `reqwest` error to a transport error.
fn map_reqwest_error(error: &reqwest::Error) -> TransportError {
    if error.is_timeout() {
        return TransportError::Timeout;
    }
    TransportError::Connection(error.to_string())
}

/// Encode the form fields as `application/x-www-form-urlencoded`.
fn encode_form(form: &[(String, String)]) -> String {
    form.iter()
        .map(|(name, value)| format!("{}={}", encode_component(name), encode_component(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Percent-encode one component the way `httpx` does.
fn encode_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            b' ' => encoded.push('+'),
            _ => {
                encoded.push('%');
                encoded.push(hex_digit(byte >> 4));
                encoded.push(hex_digit(byte & 0x0f));
            }
        }
    }
    encoded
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
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if is_xpath_safe(byte) {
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

/// Set the 15 s total request timeout from the oracle (`const.py:5`).
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);

/// Set the user agent from the oracle (`const.py:6`).
const USER_AGENT: &str = "Python_Sagemcom";

/// Set the form content type.
const FORM_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

#[cfg(test)]
mod tests;

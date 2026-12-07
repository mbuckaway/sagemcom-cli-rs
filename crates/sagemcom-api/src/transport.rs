// SPDX-License-Identifier: MIT

//! Provide the HTTP transport seam and its reqwest implementation.

use std::fmt;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::Value;

use crate::errors::ApiError;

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
///
/// `Debug` prints the method, URL and header names, redacts the cookie value,
/// and prints the form size, because the serialized envelope carries the
/// session id, the auth key and the REST session cookie.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// Set the request method.
    pub method: reqwest::Method,
    /// Set the absolute request URL.
    pub url: String,
    /// Set the extra headers; a REST request carries the session cookie here.
    pub headers: Vec<(String, String)>,
    /// Set the form fields sent as `application/x-www-form-urlencoded`.
    pub form: Vec<(String, String)>,
}

impl fmt::Debug for HttpRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let headers = self
            .headers
            .iter()
            .map(|(name, _)| {
                if name.eq_ignore_ascii_case(COOKIE_HEADER) {
                    format!("{name}: ***")
                } else {
                    name.clone()
                }
            })
            .collect::<Vec<_>>();
        formatter
            .debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &headers)
            .field("form_len", &self.form.len())
            .finish()
    }
}

/// Describe one HTTP response.
///
/// `Debug` prints the status, the header names and the body size, and redacts
/// the `set-cookie` value because it carries the REST session credential.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// Set the numeric HTTP status.
    pub status: u16,
    /// Hold the response headers with lower-cased names.
    pub headers: Vec<(String, String)>,
    /// Hold the raw response body so a non-UTF-8 reply survives.
    pub body: Vec<u8>,
}

impl fmt::Debug for HttpResponse {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let headers = self
            .headers
            .iter()
            .map(|(name, _)| {
                if name.eq_ignore_ascii_case(SET_COOKIE_HEADER) {
                    format!("{name}: ***")
                } else {
                    name.clone()
                }
            })
            .collect::<Vec<_>>();
        formatter
            .debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("headers", &headers)
            .field("body_len", &self.body.len())
            .finish()
    }
}

/// Report a transport failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    /// Report that the request never reached the wire.
    #[error("connection failed: {0}")]
    Connect(String),
    /// Report that the request was sent but the exchange failed.
    #[error("request failed after send: {0}")]
    Io(String),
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
        let HttpRequest {
            method,
            url,
            headers,
            form,
        } = request;
        let mut builder = client.request(method, url);
        for (name, value) in &headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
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
        let headers = response
            .headers()
            .iter()
            .filter_map(|(name, value)| {
                value
                    .to_str()
                    .ok()
                    .map(|value| (name.as_str().to_ascii_lowercase(), value.to_owned()))
            })
            .collect();
        let body = response
            .bytes()
            .await
            .map_err(|error| map_reqwest_error(&error))?
            .to_vec();
        Ok(HttpResponse {
            status,
            headers,
            body,
        })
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
    classify_error(error.is_timeout(), error.is_connect(), &error.to_string())
}

/// Classify one request failure without constructing a `reqwest::Error`.
///
/// The timeout wins over the connect flag. A connect failure covers a refused
/// port and a TLS handshake failure (`reqwest::Error::is_connect`). Every other
/// failure happened after the request reached the wire, so it is
/// [`TransportError::Io`].
pub(crate) fn classify_error(is_timeout: bool, is_connect: bool, message: &str) -> TransportError {
    if is_timeout {
        TransportError::Timeout
    } else if is_connect {
        TransportError::Connect(message.to_owned())
    } else {
        TransportError::Io(message.to_owned())
    }
}

/// Parse JSON and retry once without trailing commas (`sr_client.py:350-358`).
///
/// The strict parse runs first, so a valid body keeps its strings untouched.
/// Only a strict failure reaches [`strip_trailing_commas`]; the second failure
/// is a protocol error.
///
/// # Errors
///
/// Return [`ApiError::Protocol`] when the text is still invalid after one
/// trailing-comma pass.
pub(crate) fn parse_json_lenient(text: &str) -> Result<Value, ApiError> {
    if let Ok(value) = serde_json::from_str(text) {
        return Ok(value);
    }
    serde_json::from_str(&strip_trailing_commas(text))
        .map_err(|error| ApiError::Protocol(error.to_string()))
}

/// Remove each comma that precedes optional whitespace and then `}` or `]`.
///
/// One non-overlapping pass mirrors the oracle's `re.sub` (`sr_client.py:350`)
/// and respects JSON strings and backslash escapes, so a comma inside a string
/// survives. A comma that does not close the container stays, which leaves
/// `[1,,]` invalid after the pass.
fn strip_trailing_commas(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in text.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            cleaned.push(ch);
            continue;
        }
        if ch == '"' {
            in_string = true;
            cleaned.push(ch);
            continue;
        }
        if ch == ',' && closes_after_whitespace(text, index + 1) {
            continue;
        }
        cleaned.push(ch);
    }
    cleaned
}

/// Return whether the next non-whitespace character is `}` or `]`.
///
/// The text after the comma is inspected without consuming it, so a comma that
/// does not close the container keeps the whitespace that follows it.
fn closes_after_whitespace(text: &str, start: usize) -> bool {
    matches!(
        text.get(start..)
            .and_then(|rest| rest.chars().find(|ch| !ch.is_ascii_whitespace())),
        Some('}' | ']')
    )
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

/// Set the 15 s total request timeout from the oracle (`const.py:5`).
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);

/// Set the user agent from the oracle (`const.py:6`).
const USER_AGENT: &str = "Python_Sagemcom";

/// Set the cookie request header name.
pub(crate) const COOKIE_HEADER: &str = "cookie";

/// Set the `Set-Cookie` response header name.
pub(crate) const SET_COOKIE_HEADER: &str = "set-cookie";

/// Set the form content type.
const FORM_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

#[cfg(test)]
mod tests;

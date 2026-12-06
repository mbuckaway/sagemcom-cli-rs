// SPDX-License-Identifier: MIT

//! Provide the HTTP transport seam and its reqwest implementation.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::time::Duration;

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
    /// Set extra request headers as name/value pairs.
    pub headers: Vec<(String, String)>,
}

/// Describe one HTTP response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// Set the numeric HTTP status.
    pub status: u16,
    /// Hold the raw response body so a non-UTF-8 reply survives.
    pub body: Vec<u8>,
}

/// Report a transport failure.
#[derive(Debug, thiserror::Error)]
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
    client: Option<reqwest::Client>,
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
            client: Some(client),
        })
    }

    /// Add one PEM trust anchor and rebuild the client.
    ///
    /// # Errors
    ///
    /// Return [`TransportError::Tls`] when the file cannot be read, the PEM is
    /// invalid, or the HTTP client cannot be built.
    pub fn with_ca_cert(mut self, path: &Path) -> Result<Self, TransportError> {
        let pem = std::fs::read(path).map_err(|error| {
            TransportError::Tls(format!("cannot read {}: {error}", path.display()))
        })?;
        let certificate = reqwest::Certificate::from_pem_bundle(&pem)
            .map_err(|error| TransportError::Tls(error.to_string()))?
            .into_iter()
            .next()
            .ok_or_else(|| TransportError::Tls("the PEM file holds no certificate".to_owned()))?;
        self.settings.ca_cert = Some(certificate);
        self.client = Some(self.settings.build()?);
        Ok(self)
    }

    /// Disable certificate verification when `on` is true.
    #[must_use]
    pub fn with_insecure(mut self, on: bool) -> Self {
        self.settings.insecure = on;
        self.client = None;
        self
    }

    /// Return the configured total request timeout.
    #[must_use]
    pub fn timeout(&self) -> Duration {
        self.settings.timeout
    }

    /// Return the number of extra PEM trust anchors loaded, 0 or 1.
    #[must_use]
    pub fn trust_anchor_count(&self) -> usize {
        usize::from(self.settings.ca_cert.is_some())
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
        self.client = None;
        self
    }

    /// Return the stored client, or build one from the current settings.
    fn client(&self) -> Result<reqwest::Client, TransportError> {
        match &self.client {
            Some(client) => Ok(client.clone()),
            None => self.settings.build(),
        }
    }

    /// Send the request through the client.
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        let client = self.client()?;
        let HttpRequest {
            method,
            url,
            form,
            headers,
        } = request;
        let mut builder = client.request(method, url);
        let body = encode_form(&form);
        if !body.is_empty() {
            builder = builder
                .header(reqwest::header::CONTENT_TYPE, FORM_CONTENT_TYPE)
                .body(body);
        }
        for (name, value) in headers {
            builder = builder.header(name, value);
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
    ca_cert: Option<reqwest::Certificate>,
    insecure: bool,
}

impl Default for TransportSettings {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_TIMEOUT,
            ca_cert: None,
            insecure: false,
        }
    }
}

impl TransportSettings {
    /// Build a `reqwest` client from the settings.
    fn build(&self) -> Result<reqwest::Client, TransportError> {
        let builder = reqwest::Client::builder()
            .timeout(self.timeout)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(USER_AGENT)
            .no_proxy()
            .danger_accept_invalid_certs(self.insecure);
        let builder = match &self.ca_cert {
            Some(certificate) => builder.add_root_certificate(certificate.clone()),
            None => builder,
        };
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

/// Set the 15 s total request timeout from the oracle (`const.py:5`).
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);

/// Set the user agent from the oracle (`const.py:6`).
const USER_AGENT: &str = "Python_Sagemcom";

/// Set the form content type.
const FORM_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

#[cfg(test)]
mod tests;

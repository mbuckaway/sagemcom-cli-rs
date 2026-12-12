// SPDX-License-Identifier: MIT

//! Send control-plane requests over a Unix socket and resolve its path.
//!
//! Discovery follows the unified configuration: the `control.socket_path`
//! value that the caller already loaded, then the platform default. Every
//! connect failure folds into [`DaemonError::Transport`], because the CLI never
//! reports the operating-system error.

use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, ClientBuilder, RequestBuilder};
use sagemcom_config::paths::{Platform, default_socket_path};
use serde::Deserialize;
use serde_json::Value;

/// Set the host of the request URL. A Unix socket ignores it.
const BASE_URL: &str = "http://localhost";
/// Set the content type of a request that carries a JSON body.
const JSON_CONTENT_TYPE: &str = "application/json";

/// Send control-plane requests over one Unix socket.
#[derive(Debug)]
pub struct DaemonClient {
    /// Set the socket path named in a transport error.
    socket: PathBuf,
    /// Hold the HTTP client bound to the socket.
    client: Client,
}

impl DaemonClient {
    /// Build a client that connects to one Unix socket.
    ///
    /// # Errors
    ///
    /// Return [`DaemonError::Transport`] when reqwest cannot build the client.
    pub fn new(socket: PathBuf, timeout: Duration) -> Result<Self, DaemonError> {
        let client = ClientBuilder::new()
            .unix_socket(socket.as_path())
            .connect_timeout(timeout)
            .read_timeout(timeout)
            .timeout(timeout)
            .build()
            .map_err(|error| {
                DaemonError::Transport(format!("cannot build the daemon client: {error}"))
            })?;
        Ok(Self { socket, client })
    }

    /// Return the socket path this client is bound to.
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket
    }

    /// Read one resource.
    ///
    /// # Errors
    ///
    /// Return [`DaemonError::Transport`] when the request cannot reach the
    /// socket, [`DaemonError::Response`] for a typed daemon error, and
    /// [`DaemonError::Malformed`] for a body that is not the documented JSON.
    pub async fn get(&self, path: &str) -> Result<Value, DaemonError> {
        self.send(self.client.get(request_url(path))).await
    }

    /// Write one JSON body to one resource.
    ///
    /// # Errors
    ///
    /// Return [`DaemonError::Transport`] when the request cannot reach the
    /// socket, [`DaemonError::Response`] for a typed daemon error, and
    /// [`DaemonError::Malformed`] for a body that is not the documented JSON.
    pub async fn put_json(&self, path: &str, body: &Value) -> Result<Value, DaemonError> {
        let request = json_request(self.client.put(request_url(path)), body);
        self.send(request).await
    }

    /// Post one request without a body.
    ///
    /// # Errors
    ///
    /// Return [`DaemonError::Transport`] when the request cannot reach the
    /// socket, [`DaemonError::Response`] for a typed daemon error, and
    /// [`DaemonError::Malformed`] for a body that is not the documented JSON.
    pub async fn post_empty(&self, path: &str) -> Result<Value, DaemonError> {
        self.send(self.client.post(request_url(path))).await
    }

    /// Post one JSON body to one resource.
    ///
    /// # Errors
    ///
    /// Return [`DaemonError::Transport`] when the request cannot reach the
    /// socket, [`DaemonError::Response`] for a typed daemon error, and
    /// [`DaemonError::Malformed`] for a body that is not the documented JSON.
    pub async fn post_json(&self, path: &str, body: &Value) -> Result<Value, DaemonError> {
        let request = json_request(self.client.post(request_url(path)), body);
        self.send(request).await
    }

    /// Send one request and decode the response.
    async fn send(&self, request: RequestBuilder) -> Result<Value, DaemonError> {
        let response = request.send().await.map_err(|_| self.transport_error())?;
        let status = response.status().as_u16();
        let body = response.bytes().await.map_err(|_| {
            DaemonError::Transport(format!(
                "the daemon connection failed while reading the response: {}",
                self.socket.display()
            ))
        })?;
        decode_response(status, &body)
    }

    /// Return the transport error for an unreachable socket.
    ///
    /// The CLI folds every connect failure into one message and never reports
    /// the operating-system error (`DESIGN.md` §11.3).
    fn transport_error(&self) -> DaemonError {
        DaemonError::Transport(format!(
            "daemon socket not found: {}",
            self.socket.display()
        ))
    }
}

/// Build the request URL for one path.
fn request_url(path: &str) -> String {
    format!("{BASE_URL}{path}")
}

/// Attach one JSON body to a request.
fn json_request(request: RequestBuilder, body: &Value) -> RequestBuilder {
    request
        .header(CONTENT_TYPE, JSON_CONTENT_TYPE)
        .body(body.to_string())
}

/// Decode one response status and body.
fn decode_response(status: u16, body: &[u8]) -> Result<Value, DaemonError> {
    if (200..300).contains(&status) {
        return serde_json::from_slice(body).map_err(|_| DaemonError::Malformed);
    }
    Err(decode_error(status, body))
}

/// Decode one non-success response body.
fn decode_error(status: u16, body: &[u8]) -> DaemonError {
    let envelope: ErrorEnvelope = match serde_json::from_slice(body) {
        Ok(envelope) => envelope,
        Err(_) => return DaemonError::Malformed,
    };
    DaemonError::Response {
        status,
        kind: DaemonKind::from_wire(&envelope.error.kind),
        message: envelope.error.message,
        field: envelope.error.field,
    }
}

/// Report one daemon failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DaemonError {
    /// Report a socket that cannot be reached.
    #[error("{0}")]
    Transport(String),
    /// Report a typed error body from the daemon.
    ///
    /// The message stays the daemon's own text, so the CLI envelope matches
    /// the documented `{"error":{…}}` shape (`DESIGN.md` §11.2).
    #[error("{message}")]
    Response {
        /// Set the HTTP status code.
        status: u16,
        /// Set the mapped daemon error kind.
        kind: DaemonKind,
        /// Set the daemon message.
        message: String,
        /// Set the offending field, when the daemon named one.
        field: Option<String>,
    },
    /// Report a body that is not the documented JSON.
    #[error("daemon returned a malformed response")]
    Malformed,
    /// Report that no socket path resolves.
    #[error(
        "cannot resolve the daemon socket path: set `control.socket_path` in the configuration \
         file, or set HOME or XDG_RUNTIME_DIR"
    )]
    SocketPathMissing,
}

/// Name one daemon error kind from the wire vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonKind {
    /// Report a rejected configuration value.
    Validation,
    /// Report a control operation that is already running.
    Busy,
    /// Report a reboot that would exceed the daily cap.
    Cap,
    /// Report a modem or WAN transport failure during a check.
    Modem,
    /// Report a modem API that is quarantined as stuck.
    Stuck,
    /// Report an unexpected daemon failure.
    Internal,
    /// Report a peer that the socket owner does not accept.
    Forbidden,
}

impl DaemonKind {
    /// Return the wire string of this kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Validation => "validation",
            Self::Busy => "busy",
            Self::Cap => "cap",
            Self::Modem => "modem",
            Self::Stuck => "stuck",
            Self::Internal => "internal",
            Self::Forbidden => "forbidden",
        }
    }

    /// Map one wire string to a kind. An unknown string is internal.
    fn from_wire(value: &str) -> Self {
        match value {
            "validation" => Self::Validation,
            "busy" => Self::Busy,
            "cap" => Self::Cap,
            "modem" => Self::Modem,
            "stuck" => Self::Stuck,
            "forbidden" => Self::Forbidden,
            _ => Self::Internal,
        }
    }
}

/// Hold the documented error envelope.
#[derive(Deserialize)]
struct ErrorEnvelope {
    /// Hold the error object.
    error: ErrorBody,
}

/// Hold one error object from the daemon.
#[derive(Deserialize)]
struct ErrorBody {
    /// Set the daemon type string.
    #[serde(rename = "type")]
    kind: String,
    /// Set the daemon message.
    message: String,
    /// Set the offending field, when the daemon names one.
    field: Option<String>,
}

/// Resolve the socket path from the loaded configuration and the platform.
///
/// A non-empty `control.socket_path` wins. An empty value falls back to the
/// platform default under `HOME` or `XDG_RUNTIME_DIR`.
///
/// # Errors
///
/// Return [`DaemonError::SocketPathMissing`] when the configuration is empty
/// and no platform default supplies a socket path.
pub fn resolve_socket_path(
    configured: &str,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf, DaemonError> {
    if !configured.is_empty() {
        return Ok(PathBuf::from(configured));
    }
    let home = home_path(env);
    let runtime = env("XDG_RUNTIME_DIR");
    default_socket_path(Platform::current(), home.as_deref(), runtime.as_deref())
        .ok_or(DaemonError::SocketPathMissing)
}

/// Return the home directory when the environment supplies one.
fn home_path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests;

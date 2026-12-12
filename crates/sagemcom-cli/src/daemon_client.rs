// SPDX-License-Identifier: MIT

//! Send control-plane requests over a Unix socket and resolve its path.
//!
//! Discovery follows `DESIGN.md` §11.3: the `--socket` flag, then
//! `[control].socket_path` in `daemon.toml`, then the platform default.
//! Every connect failure folds into [`DaemonError::Transport`], because the
//! CLI never reports the operating-system error.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, ClientBuilder, RequestBuilder};
use serde::Deserialize;
use serde_json::Value;

/// Set the host of the request URL. A Unix socket ignores it.
const BASE_URL: &str = "http://localhost";
/// Set the content type of a request that carries a JSON body.
const JSON_CONTENT_TYPE: &str = "application/json";
/// Set the socket path used when the platform gives no home directory.
const FALLBACK_SOCKET_PATH: &str = "/tmp/sagemcom-daemon.sock";
/// Set the directory name under the XDG or home root.
const CONFIG_DIR_NAME: &str = "sagemcom";
/// Set the daemon configuration file name.
const DAEMON_FILE_NAME: &str = "daemon.toml";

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
    /// Report a daemon configuration file that cannot be used.
    #[error("cannot load daemon config {path}: {message}")]
    Discovery {
        /// Set the configuration path.
        path: PathBuf,
        /// Set the parser or operating-system message.
        message: String,
    },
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

/// Select the operating system that fixes the platform paths.
///
/// Public so the integration suite can pin both platform branches; the
/// production entry point is [`resolve_socket_path`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// Use the macOS home-directory path.
    MacOs,
    /// Use the Linux XDG paths.
    Linux,
}

/// Resolve the socket path from the flag, the config file and the platform.
///
/// # Errors
///
/// Return [`DaemonError::Discovery`] when the daemon config exists but cannot
/// be read or parsed.
pub fn resolve_socket_path(
    socket_flag: Option<&Path>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf, DaemonError> {
    if let Some(path) = socket_flag {
        return Ok(path.to_path_buf());
    }
    if let Some(path) = daemon_toml_socket(env)? {
        return Ok(path);
    }
    Ok(default_socket_path(current_platform(), env))
}

/// Read the socket path from `[control]` in the default `daemon.toml`.
fn daemon_toml_socket(
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<PathBuf>, DaemonError> {
    let Some(path) = daemon_config_path(env) else {
        return Ok(None);
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(DaemonError::Discovery {
                path,
                message: error.to_string(),
            });
        }
    };
    let file: toml::Value = match toml::from_str(&text) {
        Ok(file) => file,
        Err(error) => {
            return Err(DaemonError::Discovery {
                path,
                message: error.to_string(),
            });
        }
    };
    control_socket_path(&file, &path)
}

/// Read `[control].socket_path` from one parsed `daemon.toml`.
///
/// The daemon owns the whole file, so the other tables are ignored. The
/// `[control]` table itself is strict: an unknown key is an error rather than a
/// silent fallback to a different socket than the daemon bound.
fn control_socket_path(file: &toml::Value, path: &Path) -> Result<Option<PathBuf>, DaemonError> {
    let Some(control) = file.get("control") else {
        return Ok(None);
    };
    let Some(table) = control.as_table() else {
        return Err(discovery(path, "control must be a table"));
    };
    for key in table.keys() {
        if key != "socket_path" {
            return Err(discovery(path, &format!("unknown key control.{key}")));
        }
    }
    let Some(value) = table.get("socket_path") else {
        return Ok(None);
    };
    let Some(text) = value.as_str() else {
        return Err(discovery(path, "control.socket_path must be a string"));
    };
    Ok(Some(PathBuf::from(text)))
}

/// Build one discovery error for a `daemon.toml` that cannot be used.
fn discovery(path: &Path, message: &str) -> DaemonError {
    DaemonError::Discovery {
        path: path.to_path_buf(),
        message: message.to_owned(),
    }
}

/// Return the default daemon config path from the environment.
fn daemon_config_path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(root) = env("XDG_CONFIG_HOME").filter(|directory| !directory.is_empty()) {
        return Some(
            Path::new(&root)
                .join(CONFIG_DIR_NAME)
                .join(DAEMON_FILE_NAME),
        );
    }
    home_path(env).map(|home| {
        home.join(".config")
            .join(CONFIG_DIR_NAME)
            .join(DAEMON_FILE_NAME)
    })
}

/// Return the home directory when the environment supplies one.
fn home_path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// Return the socket path that the platform uses by default.
#[must_use]
pub fn default_socket_path(platform: Platform, env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    match platform {
        Platform::MacOs => home_path(env).map_or_else(
            || PathBuf::from(FALLBACK_SOCKET_PATH),
            |home| home.join("Library/Application Support/sagemcom/daemon.sock"),
        ),
        Platform::Linux => env("XDG_RUNTIME_DIR")
            .filter(|directory| !directory.is_empty())
            .map_or_else(
                || linux_fallback_socket_path(env),
                |directory| Path::new(&directory).join("sagemcom-daemon.sock"),
            ),
    }
}

/// Return the private socket path used when Linux has no runtime directory.
fn linux_fallback_socket_path(env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    home_path(env).map_or_else(
        || PathBuf::from(FALLBACK_SOCKET_PATH),
        |home| home.join(".local/state/sagemcom/daemon.sock"),
    )
}

/// Return the operating system that runs this build.
#[cfg(target_os = "macos")]
const fn current_platform() -> Platform {
    Platform::MacOs
}

/// Return the operating system that runs this build.
#[cfg(not(target_os = "macos"))]
const fn current_platform() -> Platform {
    Platform::Linux
}

#[cfg(test)]
mod tests;

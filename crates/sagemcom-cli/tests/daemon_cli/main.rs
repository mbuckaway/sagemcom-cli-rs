// SPDX-License-Identifier: MIT

//! Drive the daemon client over a real Unix socket.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use assert_cmd::Command;
use axum::Router;
use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use serde_json::{Value, json};
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

use sagemcom_cli::daemon_client::{DaemonClient, DaemonError};

/// Set the client bound for the fake daemon.
const TIMEOUT: Duration = Duration::from_secs(5);
/// Cap the request body that the recording daemon reads.
const FAKE_BODY_LIMIT: usize = 1024 * 1024;

/// Keep each temporary directory name unique within the process.
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// Hold one temporary directory that removes itself on drop.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Result<Self, std::io::Error> {
        let unique = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("sc-uds-{}-{unique}", std::process::id()));
        std::fs::remove_dir_all(&path).ok();
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.path).ok();
    }
}

/// Build the fake daemon router.
fn router() -> Router {
    Router::new()
        .route("/v1/status", get(|| async { r#"{"uptime_secs":12}"# }))
        .route("/v1/config", put(|body: String| async move { body }))
        .route("/v1/check", post(|| async { r#"{"ok":true}"# }))
        .route("/v1/reboot", post(|body: String| async move { body }))
}

/// Bind one Unix socket and serve the fake daemon on it.
fn serve(socket: &Path) -> Result<JoinHandle<std::io::Result<()>>, std::io::Error> {
    let listener = UnixListener::bind(socket)?;
    Ok(tokio::spawn(async move {
        axum::serve(listener, router()).await
    }))
}

/// Build one client for a socket in the temporary directory.
fn client(socket: &Path) -> Result<DaemonClient, DaemonError> {
    DaemonClient::new(socket.to_path_buf(), TIMEOUT)
}

/// Hold one request that the recording fake daemon received.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordedRequest {
    /// Set the HTTP method.
    method: String,
    /// Set the request path.
    path: String,
    /// Set the request body.
    body: String,
}

/// Hold the fixed response and the recorded requests of one fake daemon.
struct FakeState {
    /// Set the response status.
    status: u16,
    /// Set the response body.
    body: String,
    /// Hold the recorded requests.
    requests: Mutex<Vec<RecordedRequest>>,
}

impl FakeState {
    /// Record one request.
    fn push(&self, request: RecordedRequest) {
        let mut requests = self
            .requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        requests.push(request);
    }

    /// Return the recorded requests.
    fn requests(&self) -> Vec<RecordedRequest> {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// Record one request and answer with the fixed response.
async fn record(State(state): State<Arc<FakeState>>, request: Request) -> Response {
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    let body = to_bytes(request.into_body(), FAKE_BODY_LIMIT)
        .await
        .unwrap_or_default();
    state.push(RecordedRequest {
        method,
        path,
        body: String::from_utf8_lossy(&body).into_owned(),
    });
    let status = StatusCode::from_u16(state.status).unwrap_or(StatusCode::OK);
    (status, state.body.clone()).into_response()
}

/// Bind one Unix socket in a background thread and serve the recording daemon.
fn serve_recording(
    socket: &Path,
    status: u16,
    body: &str,
) -> Result<Arc<FakeState>, Box<dyn std::error::Error>> {
    let state = Arc::new(FakeState {
        status,
        body: body.to_owned(),
        requests: Mutex::new(Vec::new()),
    });
    let served = Arc::clone(&state);
    let socket = socket.to_path_buf();
    let (ready_tx, ready_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            let _ = ready_tx.send(Err(std::io::Error::other(
                "cannot build the fake daemon runtime",
            )));
            return;
        };
        runtime.block_on(async move {
            let listener = match UnixListener::bind(&socket) {
                Ok(listener) => listener,
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                    return;
                }
            };
            let _ = ready_tx.send(Ok(()));
            let app = Router::new()
                .route("/v1/status", get(record))
                .route("/v1/config", get(record).put(record))
                .with_state(served);
            let _ = axum::serve(listener, app).await;
        });
    });
    ready_rx.recv()??;
    Ok(state)
}

/// Build one `sagemcom` command that reads no real user configuration.
fn cli_command(dir: &TempDir) -> Result<Command, Box<dyn std::error::Error>> {
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env("XDG_CONFIG_HOME", dir.path().join("xdg"));
    Ok(command)
}

/// Read one JSON envelope from a command's stderr.
fn stderr_value(output: &std::process::Output) -> Result<Value, serde_json::Error> {
    serde_json::from_slice(&output.stderr)
}

#[tokio::test]
async fn daemon_client_round_trip_over_uds() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let server = serve(&socket)?;
    let client = client(&socket)?;

    // Act
    let result = client.get("/v1/status").await;

    // Assert
    assert_eq!(result, Ok(json!({"uptime_secs": 12})));
    server.abort();
    Ok(())
}

#[tokio::test]
async fn daemon_client_missing_socket_is_transport() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("missing.sock");
    let client = client(&socket)?;

    // Act
    let result = client.get("/v1/status").await;

    // Assert
    assert_eq!(
        result,
        Err(DaemonError::Transport(format!(
            "daemon socket not found: {}",
            socket.display()
        )))
    );
    Ok(())
}

#[tokio::test]
async fn daemon_client_refused_socket_is_transport() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("refused.sock");
    let listener = UnixListener::bind(&socket)?;
    drop(listener);
    let client = client(&socket)?;

    // Act
    let result = client.get("/v1/status").await;

    // Assert
    assert_eq!(
        result,
        Err(DaemonError::Transport(format!(
            "daemon socket not found: {}",
            socket.display()
        )))
    );
    Ok(())
}

#[tokio::test]
async fn daemon_client_not_a_socket_is_transport() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("regular.file");
    std::fs::write(&socket, "not a socket")?;
    let client = client(&socket)?;

    // Act
    let result = client.get("/v1/status").await;

    // Assert
    assert_eq!(
        result,
        Err(DaemonError::Transport(format!(
            "daemon socket not found: {}",
            socket.display()
        )))
    );
    Ok(())
}

#[tokio::test]
async fn daemon_client_put_json_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let server = serve(&socket)?;
    let client = client(&socket)?;
    let body = json!({"daemon": {"interval_secs": 30}});

    // Act
    let result = client.put_json("/v1/config", &body).await;

    // Assert
    assert_eq!(result, Ok(body));
    server.abort();
    Ok(())
}

#[tokio::test]
async fn daemon_client_post_empty_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let server = serve(&socket)?;
    let client = client(&socket)?;

    // Act
    let result = client.post_empty("/v1/check").await;

    // Assert
    assert_eq!(result, Ok(json!({"ok": true})));
    server.abort();
    Ok(())
}

#[tokio::test]
async fn daemon_client_post_json_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let server = serve(&socket)?;
    let client = client(&socket)?;
    let body = json!({"confirm": true});

    // Act
    let result = client.post_json("/v1/reboot", &body).await;

    // Assert
    assert_eq!(result, Ok(body));
    server.abort();
    Ok(())
}

#[test]
fn cli_daemon_status() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"uptime_secs":1234,"last_check":{"at":"2026-12-05T12:00:00Z","ok":true,"steps":{"link":"up","modem":"ok","wan":"up","sites":"ok"}},"consecutive_failures":0,"last_reboot":null,"reboots_last_24h":1,"cooldown_remaining_secs":0,"wan_state":"up","version":"0.1.0"}"#;
    let state = serve_recording(&socket, 200, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "status", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(
        value,
        json!({
            "uptime_secs": 1234,
            "last_check": {
                "at": "2026-12-05T12:00:00Z",
                "ok": true,
                "steps": {"link": "up", "modem": "ok", "wan": "up", "sites": "ok"}
            },
            "consecutive_failures": 0,
            "last_reboot": null,
            "reboots_last_24h": 1,
            "cooldown_remaining_secs": 0,
            "wan_state": "up",
            "version": "0.1.0"
        })
    );
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "GET".to_owned(),
            path: "/v1/status".to_owned(),
            body: String::new(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_status_non_object_body_exits_four() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a 2xx scalar or array is never rendered as a status.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let state = serve_recording(&socket, 200, "[]")?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "status", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("internal")
    );
    assert_eq!(
        envelope.pointer("/error/message").and_then(Value::as_str),
        Some("daemon returned a malformed response")
    );
    assert_eq!(state.requests().len(), 1);
    Ok(())
}

#[test]
fn cli_daemon_config_show() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"daemon":{"interval_secs":30,"probe_timeout_secs":5,"failure_threshold":3,"reboot_cooldown_secs":600,"max_reboots_per_day":5,"interface":"wan0"},"probes":{"sites":["https://example.com"]},"modem":{"host":"192.168.1.1","user":"admin","port":80},"control":{"socket_path":"/tmp/sagemcom-daemon.sock"}}"#;
    let state = serve_recording(&socket, 200, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .env("SAGEMCOM_PASSWORD", "supersecret")
        .args(["daemon", "config", "show", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(
        value,
        json!({
            "daemon": {
                "interval_secs": 30,
                "probe_timeout_secs": 5,
                "failure_threshold": 3,
                "reboot_cooldown_secs": 600,
                "max_reboots_per_day": 5,
                "interface": "wan0"
            },
            "probes": {"sites": ["https://example.com"]},
            "modem": {"host": "192.168.1.1", "user": "admin", "port": 80},
            "control": {"socket_path": "/tmp/sagemcom-daemon.sock"}
        })
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(!text.contains("password"));
    assert!(!text.contains("SAGEMCOM_PASSWORD"));
    assert!(!text.contains("supersecret"));
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "GET".to_owned(),
            path: "/v1/config".to_owned(),
            body: String::new(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_config_set() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"config":{"daemon":{"interval_secs":45}},"restart_required":false}"#;
    let state = serve_recording(&socket, 200, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "config",
            "set",
            "daemon.interval_secs",
            "45",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(
        value,
        json!({"config": {"daemon": {"interval_secs": 45}}, "restart_required": false})
    );
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "PUT".to_owned(),
            path: "/v1/config".to_owned(),
            body: r#"{"daemon":{"interval_secs":45}}"#.to_owned(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_config_set_unknown_key_exits_two_with_no_request()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let state = serve_recording(&socket, 200, "{}")?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "config",
            "set",
            "daemon.nope",
            "1",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("usage")
    );
    assert_eq!(
        envelope.pointer("/error/message").and_then(Value::as_str),
        Some("unknown daemon config key: daemon.nope")
    );
    assert_eq!(state.requests(), Vec::new());
    Ok(())
}

#[test]
fn cli_daemon_config_set_validation_error_keeps_envelope() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"error":{"type":"validation","message":"daemon.interval_secs must be > 0","field":"daemon.interval_secs"}}"#;
    let state = serve_recording(&socket, 400, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "config",
            "set",
            "daemon.interval_secs",
            "0",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("validation")
    );
    assert_eq!(
        envelope.pointer("/error/field").and_then(Value::as_str),
        Some("daemon.interval_secs")
    );
    assert_eq!(
        envelope.pointer("/error/message").and_then(Value::as_str),
        Some("daemon.interval_secs must be > 0")
    );
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "PUT".to_owned(),
            path: "/v1/config".to_owned(),
            body: r#"{"daemon":{"interval_secs":0}}"#.to_owned(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_config_set_string_value_is_sent_verbatim() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"config":{"modem":{"host":"a=b,c"}},"restart_required":false}"#;
    let state = serve_recording(&socket, 200, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "config",
            "set",
            "modem.host",
            "a=b,c",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "PUT".to_owned(),
            path: "/v1/config".to_owned(),
            body: r#"{"modem":{"host":"a=b,c"}}"#.to_owned(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_config_set_sites_value_is_sent_as_list() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"config":{"probes":{"sites":["a","b"]}},"restart_required":false}"#;
    let state = serve_recording(&socket, 200, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "config",
            "set",
            "probes.sites",
            "a,b",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "PUT".to_owned(),
            path: "/v1/config".to_owned(),
            body: r#"{"probes":{"sites":["a","b"]}}"#.to_owned(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_config_set_non_integer_exits_two_with_no_request()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let state = serve_recording(&socket, 200, "{}")?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "config",
            "set",
            "daemon.interval_secs",
            "soon",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(state.requests(), Vec::new());
    Ok(())
}

#[test]
fn cli_daemon_config_set_empty_site_exits_two_with_no_request()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let state = serve_recording(&socket, 200, "{}")?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "config",
            "set",
            "probes.sites",
            "a,,b",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(state.requests(), Vec::new());
    Ok(())
}

#[test]
fn cli_daemon_socket_not_found_exits_five() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("missing.sock");
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "status", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(5));
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("network")
    );
    let message = envelope
        .pointer("/error/message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(message.starts_with("daemon socket not found: "));
    Ok(())
}

#[test]
fn cli_daemon_refused_socket_exits_five() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the socket file stays after its listener drops, so connect refuses.
    let dir = TempDir::new()?;
    let socket = dir.path().join("refused.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket)?;
    drop(listener);
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "status", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(5));
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("network")
    );
    Ok(())
}

#[test]
fn cli_daemon_socket_not_a_socket_exits_five() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a regular file at the path is never a daemon socket.
    let dir = TempDir::new()?;
    let socket = dir.path().join("regular.file");
    std::fs::write(&socket, b"not a socket")?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "status", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(5));
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("network")
    );
    Ok(())
}

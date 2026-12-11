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

/// Select what the fake daemon does after it accepts a stop request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopBehavior {
    /// Remove the socket path, as the real daemon does on exit.
    Unlink,
    /// Keep the socket path, as a daemon that is still draining does.
    Keep,
}

/// Hold the fixed response and the recorded requests of one fake daemon.
struct FakeState {
    /// Set the response status.
    status: u16,
    /// Set the response body.
    body: String,
    /// Set the socket path that a stop may remove.
    socket: PathBuf,
    /// Select what a stop request does to the socket path.
    stop: StopBehavior,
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

/// Read one request into the recorded shape.
async fn read_request(request: Request) -> RecordedRequest {
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    let body = to_bytes(request.into_body(), FAKE_BODY_LIMIT)
        .await
        .unwrap_or_default();
    RecordedRequest {
        method,
        path,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}

/// Build the fixed response of one fake daemon.
fn fixed_response(state: &FakeState) -> Response {
    let status = StatusCode::from_u16(state.status).unwrap_or(StatusCode::OK);
    (status, state.body.clone()).into_response()
}

/// Record one request and answer with the fixed response.
async fn record(State(state): State<Arc<FakeState>>, request: Request) -> Response {
    let recorded = read_request(request).await;
    state.push(recorded);
    fixed_response(&state)
}

/// Record one stop request, unlink the socket when the mode says so, and answer.
async fn record_stop(State(state): State<Arc<FakeState>>, request: Request) -> Response {
    let recorded = read_request(request).await;
    state.push(recorded);
    if state.stop == StopBehavior::Unlink {
        let _ = std::fs::remove_file(&state.socket);
    }
    fixed_response(&state)
}

/// Hold the fixed response of one fake daemon.
#[derive(Debug, Clone, Copy)]
struct FakeResponse<'a> {
    /// Set the response status.
    status: u16,
    /// Set the response body.
    body: &'a str,
}

/// Bind one Unix socket in a background thread and serve the recording daemon.
fn serve_recording(
    socket: &Path,
    status: u16,
    body: &str,
) -> Result<Arc<FakeState>, Box<dyn std::error::Error>> {
    serve_recording_with(socket, FakeResponse { status, body }, StopBehavior::Keep)
}

/// Bind one Unix socket and serve a recording daemon with one stop behaviour.
fn serve_recording_with(
    socket: &Path,
    response: FakeResponse<'_>,
    stop: StopBehavior,
) -> Result<Arc<FakeState>, Box<dyn std::error::Error>> {
    let state = Arc::new(FakeState {
        status: response.status,
        body: response.body.to_owned(),
        socket: socket.to_path_buf(),
        stop,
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
                .route("/v1/check", post(record))
                .route("/v1/reboot", post(record))
                .route("/v1/stop", post(record_stop))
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
fn cli_daemon_status_forbidden_exits_four() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a peer that the socket owner rejects is a typed 403.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"error":{"type":"forbidden","message":"the peer is not the daemon owner"}}"#;
    let state = serve_recording(&socket, 403, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "status", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("forbidden")
    );
    assert_eq!(
        envelope.pointer("/error/message").and_then(Value::as_str),
        Some("the peer is not the daemon owner")
    );
    assert_eq!(state.requests().len(), 1);
    Ok(())
}

#[test]
fn cli_daemon_status_internal_exits_four() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a 500 is the daemon's typed internal error and is never retried.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"error":{"type":"internal","message":"the daemon state is unavailable"}}"#;
    let state = serve_recording(&socket, 500, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "status", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(output.stdout.as_slice(), b"");
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("internal")
    );
    assert_eq!(
        envelope.pointer("/error/message").and_then(Value::as_str),
        Some("the daemon state is unavailable")
    );
    assert_eq!(state.requests().len(), 1);
    Ok(())
}

#[test]
fn cli_daemon_status_malformed_body_exits_four() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a non-2xx body that is not the documented JSON is malformed.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let state = serve_recording(&socket, 500, "not json")?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "status", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(output.stdout.as_slice(), b"");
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
fn cli_daemon_status_records_one_get() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — one invocation sends one request and never retries.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let state = serve_recording(&socket, 200, r#"{"uptime_secs":12}"#)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "status", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let requests = state.requests();
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.method == "GET" && request.path == "/v1/status")
            .count(),
        1
    );
    assert_eq!(requests.len(), 1);
    Ok(())
}

#[test]
fn cli_daemon_config_show() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"daemon":{"interval_secs":30,"probe_timeout_secs":5,"failure_threshold":3,"reboot_cooldown_secs":600,"max_reboots_per_run":5,"interface":"wan0"},"probes":{"sites":["https://example.com"]},"modem":{"host":"192.168.1.1","user":"admin","port":80,"password":"supersecret"},"control":{"socket_path":"/tmp/sagemcom-daemon.sock"}}"#;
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
                "max_reboots_per_run": 5,
                "interface": "wan0"
            },
            "probes": {"sites": ["https://example.com"]},
            "modem": {"host": "192.168.1.1", "user": "admin", "port": 80, "password": "***"},
            "control": {"socket_path": "/tmp/sagemcom-daemon.sock"}
        })
    );
    let text = String::from_utf8_lossy(&output.stdout);
    // The served body carries a password so the assertions prove the output
    // pipeline redacts it, rather than merely proving the fake never sent one.
    assert!(text.contains("\"password\":\"***\""));
    assert!(!text.contains("supersecret"));
    assert!(!text.contains("SAGEMCOM_PASSWORD"));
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
fn cli_daemon_config_set_weekly_pair_in_one_request() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — both halves of the weekly pair, which validate only together.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"config":{"daemon":{"scheduled_reboot_weekday":"Sat","scheduled_reboot_time":"03:00"}},"restart_required":false}"#;
    let state = serve_recording(&socket, 200, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "config",
            "set",
            "daemon.scheduled_reboot_weekday",
            "Sat",
            "daemon.scheduled_reboot_time",
            "03:00",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert — one PUT with both keys in one body.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "PUT".to_owned(),
            path: "/v1/config".to_owned(),
            body:
                r#"{"daemon":{"scheduled_reboot_weekday":"Sat","scheduled_reboot_time":"03:00"}}"#
                    .to_owned(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_config_set_weekly_pair_disable_in_one_request()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — empty values disable both halves in one request.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"config":{"daemon":{"scheduled_reboot_weekday":"","scheduled_reboot_time":""}},"restart_required":false}"#;
    let state = serve_recording(&socket, 200, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "config",
            "set",
            "daemon.scheduled_reboot_weekday",
            "",
            "daemon.scheduled_reboot_time",
            "",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert — one PUT clears both keys together.
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "PUT".to_owned(),
            path: "/v1/config".to_owned(),
            body: r#"{"daemon":{"scheduled_reboot_weekday":"","scheduled_reboot_time":""}}"#
                .to_owned(),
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

#[test]
fn cli_daemon_check_now() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a completed cycle renders its result object.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let state = serve_recording(&socket, 200, r#"{"ok":true}"#)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "check-now", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(value, json!({"ok": true}));
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "POST".to_owned(),
            path: "/v1/check".to_owned(),
            body: String::new(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_check_now_reports_false() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a failed cycle still answers 200 and renders `ok: false`.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body =
        r#"{"ok":false,"steps":{"link":"up","modem":"failed","wan":"down","sites":"skipped"}}"#;
    let state = serve_recording(&socket, 200, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "check-now", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(
        value,
        json!({
            "ok": false,
            "steps": {"link": "up", "modem": "failed", "wan": "down", "sites": "skipped"}
        })
    );
    assert_eq!(state.requests().len(), 1);
    Ok(())
}

#[test]
fn cli_daemon_check_now_busy_exits_four_once() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a busy cycle is the daemon's typed error and is never retried.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"error":{"type":"busy","message":"a check cycle is already running"}}"#;
    let state = serve_recording(&socket, 409, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "check-now", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("busy")
    );
    assert_eq!(
        envelope.pointer("/error/message").and_then(Value::as_str),
        Some("a check cycle is already running")
    );
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "POST".to_owned(),
            path: "/v1/check".to_owned(),
            body: String::new(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_check_now_modem_exits_four_once() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a 502 is the daemon's typed modem error and is never retried.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"error":{"type":"modem","message":"the modem probe failed"}}"#;
    let state = serve_recording(&socket, 502, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "check-now", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("modem")
    );
    assert_eq!(
        envelope.pointer("/error/message").and_then(Value::as_str),
        Some("the modem probe failed")
    );
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "POST".to_owned(),
            path: "/v1/check".to_owned(),
            body: String::new(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_stop() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the fake daemon unlinks its socket when it accepts the stop.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let response = FakeResponse {
        status: 200,
        body: r#"{"stopping":true}"#,
    };
    let state = serve_recording_with(&socket, response, StopBehavior::Unlink)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "stop", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(value, json!({"stopping": true}));
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "POST".to_owned(),
            path: "/v1/stop".to_owned(),
            body: String::new(),
        }]
    );
    assert!(!socket.exists());
    Ok(())
}

#[test]
fn cli_daemon_reboot_confirm() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a confirmed reboot posts the exact body and renders the 202 object.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let state = serve_recording(&socket, 202, r#"{"accepted":true}"#)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "reboot",
            "--yes",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(value, json!({"accepted": true}));
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "POST".to_owned(),
            path: "/v1/reboot".to_owned(),
            body: r#"{"confirm":true}"#.to_owned(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_reboot_without_yes_exits_six_no_request() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the destructive gate precedes every request.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let state = serve_recording(&socket, 202, r#"{"accepted":true}"#)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "reboot", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(6));
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("confirmation_required")
    );
    assert_eq!(
        envelope.pointer("/error/message").and_then(Value::as_str),
        Some("daemon reboot is destructive; re-run with --yes (or --dry-run to preview)")
    );
    assert_eq!(state.requests(), Vec::new());
    Ok(())
}

#[test]
fn cli_daemon_reboot_dry_run_sends_nothing() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the preview precedes discovery, so the missing socket is never
    // resolved and the running fake daemon records no request.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let state = serve_recording(&socket, 202, r#"{"accepted":true}"#)?;
    let missing = dir.path().join("missing.sock");
    let missing_text = missing.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "reboot",
            "--dry-run",
            "--socket",
            missing_text.as_ref(),
        ])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"dry_run\":true,\"request\":{\"method\":\"POST\",\"path\":\"/v1/reboot\",\"body\":{\"confirm\":true}}}\n"
    );
    assert_eq!(state.requests(), Vec::new());
    Ok(())
}

#[test]
fn cli_daemon_reboot_busy_exits_four_once() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a busy cycle is the daemon's typed error and is never retried.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"error":{"type":"busy","message":"a check cycle is already running"}}"#;
    let state = serve_recording(&socket, 409, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "reboot",
            "--yes",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("busy")
    );
    assert_eq!(
        envelope.pointer("/error/message").and_then(Value::as_str),
        Some("a check cycle is already running")
    );
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "POST".to_owned(),
            path: "/v1/reboot".to_owned(),
            body: r#"{"confirm":true}"#.to_owned(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_reboot_cap_exits_four_once() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a reboot at the daily cap is the daemon's typed error and is
    // never retried.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let body = r#"{"error":{"type":"cap","message":"the daily reboot cap is reached"}}"#;
    let state = serve_recording(&socket, 409, body)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args([
            "daemon",
            "reboot",
            "--yes",
            "--socket",
            socket_text.as_ref(),
        ])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(4));
    let envelope = stderr_value(&output)?;
    assert_eq!(
        envelope.pointer("/error/type").and_then(Value::as_str),
        Some("cap")
    );
    assert_eq!(
        envelope.pointer("/error/message").and_then(Value::as_str),
        Some("the daily reboot cap is reached")
    );
    assert_eq!(
        state.requests(),
        vec![RecordedRequest {
            method: "POST".to_owned(),
            path: "/v1/reboot".to_owned(),
            body: r#"{"confirm":true}"#.to_owned(),
        }]
    );
    Ok(())
}

#[test]
fn cli_daemon_stop_socket_still_present_warns() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a daemon that keeps its socket still accepted the stop; the
    // CLI waits the 5 s cap and then warns without failing.
    let dir = TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    let response = FakeResponse {
        status: 200,
        body: r#"{"stopping":true}"#,
    };
    let state = serve_recording_with(&socket, response, StopBehavior::Keep)?;
    let socket_text = socket.to_string_lossy();
    let mut command = cli_command(&dir)?;

    // Act
    let output = command
        .args(["daemon", "stop", "--socket", socket_text.as_ref()])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(value, json!({"stopping": true}));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "the daemon socket is still present after the stop; the daemon may still be draining\n"
    );
    assert_eq!(state.requests().len(), 1);
    assert!(socket.exists());
    Ok(())
}

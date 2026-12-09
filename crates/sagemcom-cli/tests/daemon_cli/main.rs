// SPDX-License-Identifier: MIT

//! Drive the daemon client over a real Unix socket.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::Router;
use axum::routing::{get, post, put};
use serde_json::json;
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

use sagemcom_cli::daemon_client::{DaemonClient, DaemonError};

/// Set the client bound for the fake daemon.
const TIMEOUT: Duration = Duration::from_secs(5);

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

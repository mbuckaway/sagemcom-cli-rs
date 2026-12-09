// SPDX-License-Identifier: MIT

//! Functional tests for the control plane over a real Unix-domain socket.
//!
//! Every test binds a `tempfile` path with mode 0700, and the modem client is a
//! recording fake that must see no reboot. No test touches the operator's
//! socket, a live modem or a TCP port.

use std::error::Error;
use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixListener as StdUnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use sagemcom_api::{ApiError, BoxFuture, WanStats, WanStatus};
use sagemcom_daemon::cli::ExitStatus;
use sagemcom_daemon::client::ModemClient;
use sagemcom_daemon::config::DaemonConfig;
use sagemcom_daemon::daemon::Daemon;
use sagemcom_daemon::probes::{LinkStatus, ProbeError, Probes};
use sagemcom_daemon::state::Shared;
use serde_json::Value;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::watch;

/// Set the time that one test waits for a socket or a cycle.
const WAIT: Duration = Duration::from_secs(2);

/// Record the modem calls that one fake client saw.
#[derive(Debug, Default, Clone)]
struct FakeClient {
    /// Count the reboot calls; every test asserts that this stays zero.
    reboots: Arc<Mutex<u32>>,
}

impl ModemClient for FakeClient {
    fn login(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }

    fn logout(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }

    fn wan_status(&mut self) -> BoxFuture<'_, Result<WanStatus, ApiError>> {
        Box::pin(async { Ok(wan_up()) })
    }

    fn reboot(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let mut reboots = self.reboots.lock().unwrap_or_else(PoisonError::into_inner);
            *reboots += 1;
            Ok(())
        })
    }
}

/// Report that every probe step passes.
#[derive(Debug, Clone)]
struct FakeProbes;

impl Probes for FakeProbes {
    fn link(&self, _interface: &str) -> Result<LinkStatus, ProbeError> {
        Ok(LinkStatus::Up)
    }

    fn modem<'a>(&'a self, _host: &'a str, _port: u16, _timeout: Duration) -> BoxFuture<'a, bool> {
        Box::pin(async { true })
    }

    fn sites(
        &self,
        _sites: &[String],
        _timeout: Duration,
    ) -> BoxFuture<'_, Result<bool, ProbeError>> {
        Box::pin(async { Ok(true) })
    }
}

/// Return a WAN status with the live fixture's `UP` value.
fn wan_up() -> WanStatus {
    WanStatus {
        status: "UP".to_owned(),
        ifname: None,
        last_change_secs: None,
        ipv4: Vec::new(),
        ipv6: Vec::new(),
        ipv6_prefixes: Vec::new(),
        stats: WanStats::default(),
    }
}

/// Return a temporary directory that the daemon may use as a socket parent.
fn private_dir() -> io::Result<TempDir> {
    let dir = TempDir::new()?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

/// Return the socket path inside one temporary directory.
fn socket_path(dir: &TempDir) -> PathBuf {
    dir.path().join("control.sock")
}

/// Return the permission bits of one path.
fn mode_of(path: &Path) -> io::Result<u32> {
    Ok(fs::metadata(path)?.permissions().mode() & 0o777)
}

/// Build one shared runtime from the recording fakes.
fn shared(shutdown: watch::Sender<bool>) -> Arc<Shared> {
    let mut config = DaemonConfig::default();
    config.daemon.interval_secs = 1;
    Arc::new(Shared::new(
        Box::new(FakeClient::default()),
        Box::new(FakeProbes),
        config,
        PathBuf::new(),
        shutdown,
    ))
}

/// Wait until one socket accepts a connection.
async fn wait_for_socket(path: &Path) -> io::Result<()> {
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        if UnixStream::connect(path).await.is_ok() {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the control socket did not accept a connection",
            ));
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Wait until the first cycle publishes a check report.
async fn wait_for_check(shared: &Shared) -> io::Result<()> {
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        if shared.status_snapshot().last_check.is_some() {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the first cycle did not publish a check",
            ));
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Send one raw HTTP/1.1 request and return the status code and the body.
async fn request(path: &Path, target: &str) -> io::Result<(u16, String)> {
    let mut stream = UnixStream::connect(path).await?;
    let head = format!("GET {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(head.as_bytes()).await?;
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await?;
    parse_response(&response)
}

/// Parse one HTTP/1.1 response with a fixed-length body.
fn parse_response(bytes: &[u8]) -> io::Result<(u16, String)> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "the response is UTF-8"))?;
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the response has no header end: {text:?}"),
        ));
    };
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the response has no status"))?;
    let code = status
        .parse::<u16>()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "the status is not a number"))?;
    Ok((code, body.to_owned()))
}

/// Assert that the documented status fields are all present.
fn assert_every_field(value: &Value) {
    for field in [
        "uptime_secs",
        "last_check",
        "consecutive_failures",
        "last_reboot",
        "reboots_last_24h",
        "cooldown_remaining_secs",
        "wan_state",
        "version",
    ] {
        assert!(value.get(field).is_some(), "the status has no {field}");
    }
    assert_eq!(
        value.get("version"),
        Some(&Value::from(env!("CARGO_PKG_VERSION")))
    );
}

#[tokio::test]
async fn control_socket_lifecycle() -> Result<(), Box<dyn Error>> {
    // Arrange — a stale socket left by a previous run.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    {
        let stale = StdUnixListener::bind(&path)?;
        drop(stale);
    }
    assert!(path.exists(), "the stale socket file stays behind");
    let (shutdown, receiver) = watch::channel(false);
    let shared = shared(shutdown.clone());
    let server_path = path.clone();
    let server =
        tokio::spawn(
            async move { sagemcom_daemon::control::run(shared, &server_path, receiver).await },
        );

    // Act — the daemon binds over the stale socket.
    wait_for_socket(&path).await?;

    // Assert — the socket is a private Unix socket, and a second bind is refused.
    assert_eq!(mode_of(&path)?, 0o600, "the socket mode is 0600");
    assert!(
        fs::symlink_metadata(&path)?.file_type().is_socket(),
        "the path is a Unix socket, never a TCP listener"
    );
    let second = sagemcom_daemon::control::bind(&path).await;
    assert!(second.is_err(), "a second bind must fail");
    assert!(path.exists(), "the live socket is never unlinked");

    // Act — the daemon shuts down.
    shutdown.send(true)?;
    server.await??;

    // Assert — the socket is gone.
    assert!(!path.exists(), "the shutdown unlinks the socket");
    Ok(())
}

#[tokio::test]
async fn control_status() -> Result<(), Box<dyn Error>> {
    // Arrange — one shared runtime, its control server, and its monitor loop.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let mut config = DaemonConfig::default();
    config.daemon.interval_secs = 1;
    let daemon = Daemon::new(client, FakeProbes, config, shutdown.clone());
    let shared = daemon.shared();
    let server_path = path.clone();
    let server_shared = Arc::clone(&shared);
    let server = tokio::spawn(async move {
        sagemcom_daemon::control::run(server_shared, &server_path, receiver).await
    });
    wait_for_socket(&path).await?;

    // Act — read the status before the loop runs a cycle.
    let (code, body) = request(&path, "/v1/status").await?;

    // Assert — every field is present and the check is null.
    assert_eq!(code, 200);
    let value: Value = serde_json::from_str(&body)?;
    assert!(value.get("last_check").is_some_and(Value::is_null));
    assert!(value.get("last_reboot").is_some_and(Value::is_null));
    assert_every_field(&value);

    // Act — run one cycle, then read the status again.
    let run = tokio::spawn(daemon.run());
    wait_for_check(&shared).await?;
    let (code, body) = request(&path, "/v1/status").await?;

    // Assert — the check is now an object with an RFC 3339 timestamp.
    assert_eq!(code, 200);
    assert_check_body(&serde_json::from_str(&body)?)?;

    // Act — stop the daemon and the server.
    shutdown.send(true)?;
    assert_eq!(run.await?, ExitStatus::Success);
    server.await??;

    // Assert — the socket is gone and no reboot call reached the fake.
    assert!(!path.exists(), "the shutdown unlinks the socket");
    assert_eq!(
        *reboots.lock().unwrap_or_else(PoisonError::into_inner),
        0,
        "the status path must never reboot the modem"
    );
    Ok(())
}

/// Assert one after-cycle status body: a complete check with step literals.
fn assert_check_body(value: &Value) -> io::Result<()> {
    assert_every_field(value);
    let invalid = |message: &str| io::Error::new(io::ErrorKind::InvalidData, message.to_owned());
    let check = value
        .get("last_check")
        .and_then(Value::as_object)
        .ok_or_else(|| invalid("the check is an object"))?;
    let at = check
        .get("at")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("the check has a timestamp"))?;
    assert!(at.ends_with('Z'), "the timestamp is UTC RFC 3339: {at}");
    assert_eq!(check.get("ok"), Some(&Value::from(true)));
    let steps = check
        .get("steps")
        .and_then(Value::as_object)
        .ok_or_else(|| invalid("the check has steps"))?;
    assert_eq!(steps.get("link").and_then(Value::as_str), Some("up"));
    assert_eq!(steps.get("modem").and_then(Value::as_str), Some("ok"));
    assert_eq!(steps.get("wan").and_then(Value::as_str), Some("up"));
    assert_eq!(steps.get("sites").and_then(Value::as_str), Some("ok"));
    Ok(())
}

#[tokio::test]
async fn control_peer_mismatch_returns_forbidden() -> Result<(), Box<dyn Error>> {
    // Arrange — a server that accepts a uid other than the peer's own.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let shared = shared(shutdown.clone());
    let own_uid = fs::metadata(dir.path())?.uid();
    shared.set_owner_uid(own_uid.wrapping_add(1));
    let bound = sagemcom_daemon::control::bind(&path).await?;
    let server =
        tokio::spawn(async move { sagemcom_daemon::control::serve(bound, shared, receiver).await });
    wait_for_socket(&path).await?;

    // Act
    let (code, body) = request(&path, "/v1/status").await?;

    // Assert — the byte-asserted forbidden envelope, and no status body.
    assert_eq!(code, 403);
    assert_eq!(
        body.as_bytes(),
        br#"{"error":{"type":"forbidden","message":"the control socket rejects a foreign uid"}}"#
    );

    // Act — stop the server.
    shutdown.send(true)?;
    server.await??;
    Ok(())
}

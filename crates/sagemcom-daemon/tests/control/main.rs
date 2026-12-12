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
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sagemcom_api::{ApiError, BoxFuture, WanStats, WanStatus};
use sagemcom_config::{Config, HiddenString, template};
use sagemcom_daemon::cli::ExitStatus;
use sagemcom_daemon::client::ModemClient;
use sagemcom_daemon::control::{BoundControl, ControlError};
use sagemcom_daemon::daemon::Daemon;
use sagemcom_daemon::probes::{LinkStatus, ProbeError, Probes};
use sagemcom_daemon::state::Shared;
use serde_json::{Value, json};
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
    /// Report whether the reboot call fails.
    reboot_fails: bool,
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

    #[expect(clippy::expect_used, reason = "a poisoned test lock is a bug")]
    fn reboot(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        let reboots = Arc::clone(&self.reboots);
        let fails = self.reboot_fails;
        Box::pin(async move {
            *reboots.lock().expect("the reboot record is not poisoned") += 1;
            if fails {
                Err(ApiError::Connection("refused".to_owned()))
            } else {
                Ok(())
            }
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

/// Report a link and a site result that pass, with a modem that does not answer.
#[derive(Debug, Clone)]
struct DownModemProbes;

impl Probes for DownModemProbes {
    fn link(&self, _interface: &str) -> Result<LinkStatus, ProbeError> {
        Ok(LinkStatus::Up)
    }

    fn modem<'a>(&'a self, _host: &'a str, _port: u16, _timeout: Duration) -> BoxFuture<'a, bool> {
        Box::pin(async { false })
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
    shared_with(FakeClient::default(), shutdown)
}

/// Build one shared runtime around one recording fake client.
fn shared_with(client: FakeClient, shutdown: watch::Sender<bool>) -> Arc<Shared> {
    shared_with_probes(client, Box::new(FakeProbes), shutdown)
}

/// Build one shared runtime around one fake client and one probe set.
fn shared_with_probes(
    client: FakeClient,
    probes: Box<dyn Probes + Send + Sync>,
    shutdown: watch::Sender<bool>,
) -> Arc<Shared> {
    let mut config = Config::default();
    config.daemon.interval_secs = 1;
    Arc::new(Shared::new(
        Box::new(client),
        probes,
        config,
        PathBuf::new(),
        shutdown,
    ))
}

/// Build one configuration that passes validation and names a private socket.
fn valid_config(dir: &TempDir) -> Config {
    let mut config = Config::default();
    config.daemon.interval_secs = 1;
    "192.168.1.1".clone_into(&mut config.modem.host);
    "admin".clone_into(&mut config.modem.user);
    config.modem.password = HiddenString::from("hunter2");
    config.control.socket_path = socket_path(dir).to_string_lossy().into_owned();
    config
}

/// Write one configuration with mode 0600 and return its path.
fn write_config(dir: &TempDir, config: &Config) -> Result<PathBuf, Box<dyn Error>> {
    let path = dir.path().join("config.toml");
    fs::write(&path, template::render(config))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

/// Return the reboot calls that one fake client recorded.
#[expect(clippy::expect_used, reason = "a poisoned test lock is a bug")]
fn reboot_count(reboots: &Arc<Mutex<u32>>) -> u32 {
    *reboots.lock().expect("the reboot record is not poisoned")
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

/// Send one raw `GET` request and return the status code and the body.
async fn request(path: &Path, target: &str) -> io::Result<(u16, String)> {
    send(path, "GET", target, None).await
}

/// Send one raw HTTP/1.1 request with an optional JSON body.
///
/// The read runs to end of stream, so the caller holds the complete body before
/// it asserts anything that a shutdown may unlink.
#[expect(
    clippy::too_many_arguments,
    reason = "the socket, method, target and optional body are the whole request"
)]
async fn send(
    path: &Path,
    method: &str,
    target: &str,
    body: Option<&str>,
) -> io::Result<(u16, String)> {
    let mut stream = UnixStream::connect(path).await?;
    let body = body.unwrap_or("");
    let head = format!(
        "{method} {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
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

    // Act — the daemon binds over the stale socket.
    let server = start_control(shared, &path, receiver).await?;

    // Assert — the socket is a private Unix socket, and a second bind is refused.
    assert_eq!(mode_of(&path)?, 0o600, "the socket mode is 0600");
    assert!(
        fs::symlink_metadata(&path)?.file_type().is_socket(),
        "the path is a Unix socket, never a TCP listener"
    );
    let second = sagemcom_daemon::control::bind(&path).await;
    let error = second.expect_err("a second bind must fail");
    assert!(
        matches!(error, ControlError::LiveSocket { .. }),
        "unexpected error: {error}"
    );
    assert!(
        error.to_string().contains("live socket"),
        "unexpected message: {error}"
    );
    assert!(path.exists(), "the live socket is never unlinked");

    // Act — the daemon shuts down.
    shutdown.send(true)?;
    server.finish(&path).await?;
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
    let mut config = Config::default();
    config.daemon.interval_secs = 1;
    let daemon = Daemon::new(client, FakeProbes, config, shutdown.clone());
    let shared = daemon.shared();
    let server = start_control(Arc::clone(&shared), &path, receiver).await?;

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
    server.finish(&path).await?;

    // Assert — no reboot call reached the fake.
    assert_eq!(
        reboot_count(&reboots),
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
    let listener = bound.clone();
    let server =
        tokio::spawn(
            async move { sagemcom_daemon::control::serve(listener, shared, receiver).await },
        );
    wait_for_socket(&path).await?;

    // Act
    let (code, body) = request(&path, "/v1/status").await?;

    // Assert — the byte-asserted forbidden envelope, and no status body.
    assert_eq!(code, 403);
    assert_eq!(
        body.as_bytes(),
        br#"{"error":{"type":"forbidden","message":"the control socket rejects a foreign uid"}}"#
    );

    // Act — stop the server and unlink the socket.
    shutdown.send(true)?;
    server.await??;
    bound.unlink_if_ours()?;
    Ok(())
}

/// Hold one running control server and the bound identity that unlinks it.
struct Server {
    /// Hold the serving task.
    handle: tokio::task::JoinHandle<io::Result<()>>,
    /// Hold the bound socket identity.
    bound: BoundControl,
}

impl Server {
    /// Await the drained server, then unlink the socket and require it gone.
    async fn finish(self, path: &Path) -> io::Result<()> {
        let served = self.handle.await.map_err(io::Error::other)?;
        served?;
        self.bound.unlink_if_ours()?;
        if path.exists() {
            return Err(io::Error::other("the shutdown did not unlink the socket"));
        }
        Ok(())
    }
}

/// Start one control server over a temporary socket and wait until it accepts.
async fn start_control(
    shared: Arc<Shared>,
    path: &Path,
    receiver: watch::Receiver<bool>,
) -> io::Result<Server> {
    let bound = sagemcom_daemon::control::bind(path)
        .await
        .map_err(io::Error::other)?;
    shared.set_owner_uid(bound.owner_uid());
    let served = bound.clone();
    let handle =
        tokio::spawn(
            async move { sagemcom_daemon::control::serve(served, shared, receiver).await },
        );
    wait_for_socket(path).await?;
    Ok(Server { handle, bound })
}

#[tokio::test]
async fn control_config_get() -> Result<(), Box<dyn Error>> {
    // Arrange — a daemon whose effective configuration is known.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let config = valid_config(&dir);
    let config_path = write_config(&dir, &config)?;
    let daemon = Daemon::with_config_path(
        FakeClient::default(),
        FakeProbes,
        config,
        config_path,
        shutdown.clone(),
    );
    let server = start_control(daemon.shared(), &path, receiver).await?;

    // Act
    let (code, body) = send(&path, "GET", "/v1/config", None).await?;

    // Assert — the redacted view names the settings and hides the password.
    assert_eq!(code, 200);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["modem"]["host"], Value::from("192.168.1.1"));
    assert_eq!(value["modem"]["password"], Value::from("***"));
    assert_eq!(value["daemon"]["interval_secs"], Value::from(1));
    assert!(
        !body.contains("hunter2"),
        "the view must not leak the password: {body}"
    );

    // Act — stop the server.
    shutdown.send(true)?;
    server.finish(&path).await?;
    Ok(())
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one test walks every reload outcome against one server"
)]
async fn control_reload() -> Result<(), Box<dyn Error>> {
    // Arrange — a daemon that re-reads its configuration file.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let config = valid_config(&dir);
    let config_path = write_config(&dir, &config)?;
    let daemon = Daemon::with_config_path(
        FakeClient::default(),
        FakeProbes,
        config.clone(),
        config_path,
        shutdown.clone(),
    );
    let server = start_control(daemon.shared(), &path, receiver).await?;

    // Act — change one field in the file, then reload.
    let mut updated = config.clone();
    updated.daemon.interval_secs = 30;
    write_config(&dir, &updated)?;
    let (code, body) = send(&path, "POST", "/v1/reload", None).await?;

    // Assert — only that field changed and no restart is required.
    assert_eq!(code, 200);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["config"]["daemon"]["interval_secs"], Value::from(30));
    assert_eq!(
        value["config"]["modem"]["host"],
        Value::from(config.modem.host.clone())
    );
    assert_eq!(value["restart_required"], json!([]));

    // Act — a socket-path change.
    let moved = dir.path().join("moved").join("daemon.sock");
    let mut moved_config = updated.clone();
    moved_config.control.socket_path = moved.to_string_lossy().into_owned();
    write_config(&dir, &moved_config)?;
    let (code, body) = send(&path, "POST", "/v1/reload", None).await?;

    // Assert — the restart is requested and the live socket does not rebind.
    assert_eq!(code, 200);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["restart_required"], json!(["control.socket_path"]));
    assert!(!moved.exists(), "the new socket path is not bound");
    let (code, _) = send(&path, "GET", "/v1/status", None).await?;
    assert_eq!(code, 200, "the old socket still serves");

    // Act — an invalid file.
    let mut invalid = moved_config.clone();
    invalid.daemon.interval_secs = 0;
    write_config(&dir, &invalid)?;
    let (code, body) = send(&path, "POST", "/v1/reload", None).await?;

    // Assert — a 400 that names the key, and the running configuration is kept.
    assert_eq!(code, 400);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["error"]["type"], Value::from("validation"));
    assert!(
        value["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("daemon.interval_secs")),
        "the error names the key: {body}"
    );
    let (code, body) = send(&path, "GET", "/v1/config", None).await?;
    assert_eq!(code, 200);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["daemon"]["interval_secs"], Value::from(30));
    assert_eq!(
        value["control"]["socket_path"],
        Value::from(moved.to_string_lossy().as_ref())
    );

    // Act — stop the server.
    shutdown.send(true)?;
    server.finish(&path).await?;
    Ok(())
}

#[tokio::test]
async fn control_check_busy() -> Result<(), Box<dyn Error>> {
    // Arrange — a server whose cycle lock the test holds.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared_with(client, shutdown.clone());
    let server = start_control(Arc::clone(&shared), &path, receiver).await?;
    let guard = shared.cycle_lock().lock().await;

    // Act
    let (code, body) = send(&path, "POST", "/v1/check", None).await?;

    // Assert — a 409 busy, never a queued cycle.
    assert_eq!(code, 409);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["error"]["type"], Value::from("busy"));
    assert_eq!(reboot_count(&reboots), 0);

    // Act — stop the server.
    drop(guard);
    shutdown.send(true)?;
    server.finish(&path).await?;
    Ok(())
}

#[tokio::test]
async fn control_check_success_snapshot() -> Result<(), Box<dyn Error>> {
    // Arrange — a server whose fakes all pass.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared_with(client, shutdown.clone());
    let server = start_control(Arc::clone(&shared), &path, receiver).await?;

    // Act
    let (code, body) = send(&path, "POST", "/v1/check", None).await?;

    // Assert — a 200 report, and the status publishes the same report.
    assert_eq!(code, 200);
    let check: Value = serde_json::from_str(&body)?;
    assert_eq!(check["ok"], Value::from(true));
    assert_eq!(check["steps"]["link"], Value::from("up"));
    assert_eq!(check["steps"]["modem"], Value::from("ok"));
    assert_eq!(check["steps"]["wan"], Value::from("up"));
    assert_eq!(check["steps"]["sites"], Value::from("ok"));
    let (code, body) = send(&path, "GET", "/v1/status", None).await?;
    assert_eq!(code, 200);
    let status: Value = serde_json::from_str(&body)?;
    assert_eq!(status["last_check"], check);
    assert_eq!(reboot_count(&reboots), 0);

    // Act — stop the server.
    shutdown.send(true)?;
    server.finish(&path).await?;
    Ok(())
}

#[tokio::test]
async fn control_reboot_requires_confirm() -> Result<(), Box<dyn Error>> {
    // Arrange — a server with a recording fake.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared_with(client, shutdown.clone());
    let server = start_control(shared, &path, receiver).await?;

    // Act and assert — an empty body, a false confirm and an extra key are 400.
    for body in ["{}", r#"{"confirm":false}"#, r#"{"confirm":true,"x":1}"#] {
        let (code, response) = send(&path, "POST", "/v1/reboot", Some(body)).await?;
        assert_eq!(code, 400, "body: {body}");
        let value: Value = serde_json::from_str(&response)?;
        assert_eq!(value["error"]["type"], Value::from("validation"));
    }

    // Assert — no reboot reached the fake.
    assert_eq!(reboot_count(&reboots), 0, "a refused reboot calls nothing");

    // Act — stop the server.
    shutdown.send(true)?;
    server.finish(&path).await?;
    Ok(())
}

#[tokio::test]
async fn control_reboot_cap() -> Result<(), Box<dyn Error>> {
    // Arrange — a server with a recording fake and the default cap of twelve.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared_with(client, shutdown.clone());
    let server = start_control(shared, &path, receiver).await?;

    // Act — twelve manual reboots fill the rolling window.
    for index in 0..12 {
        let (code, _) = send(&path, "POST", "/v1/reboot", Some(r#"{"confirm":true}"#)).await?;
        assert_eq!(code, 202, "reboot {index} is accepted");
    }
    assert_eq!(reboot_count(&reboots), 12);
    let (code, body) = send(&path, "POST", "/v1/reboot", Some(r#"{"confirm":true}"#)).await?;

    // Assert — the cap refuses the thirteenth with a 409 and no new call.
    assert_eq!(code, 409);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["error"]["type"], Value::from("cap"));
    assert_eq!(reboot_count(&reboots), 12, "the cap records nothing");

    // Act — stop the server.
    shutdown.send(true)?;
    server.finish(&path).await?;
    Ok(())
}

#[tokio::test]
async fn control_reboot_one_call() -> Result<(), Box<dyn Error>> {
    // Arrange — a server with a recording fake and an empty policy.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared_with(client, shutdown.clone());
    let server = start_control(shared, &path, receiver).await?;

    // Act
    let (code, body) = send(&path, "POST", "/v1/reboot", Some(r#"{"confirm":true}"#)).await?;

    // Assert — a 202 with exactly one modem call.
    assert_eq!(code, 202);
    assert_eq!(
        serde_json::from_str::<Value>(&body)?,
        json!({"accepted": true})
    );
    assert_eq!(reboot_count(&reboots), 1, "exactly one reboot call");

    // Act — stop the server.
    shutdown.send(true)?;
    server.finish(&path).await?;
    Ok(())
}

#[tokio::test]
async fn control_stop() -> Result<(), Box<dyn Error>> {
    // Arrange — a full daemon: the loop and the server share one shutdown.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let mut config = Config::default();
    config.daemon.interval_secs = 1;
    config.modem.host = "192.168.1.1".to_owned();
    let daemon = Daemon::new(client, FakeProbes, config, shutdown.clone());
    let shared = daemon.shared();
    let run = tokio::spawn(daemon.run());
    let server = start_control(Arc::clone(&shared), &path, receiver).await?;

    // Act — read the whole 200 body to end of stream.
    let (code, body) = send(&path, "POST", "/v1/stop", None).await?;

    // Assert — the response completed before the daemon returned.
    assert_eq!(code, 200);
    assert_eq!(
        serde_json::from_str::<Value>(&body)?,
        json!({"stopping": true})
    );

    // Assert — the loop stops, the server unlinks and the socket is gone.
    assert_eq!(run.await?, ExitStatus::Success);
    server.finish(&path).await?;
    assert_eq!(reboot_count(&reboots), 0, "stop never reboots the modem");
    Ok(())
}

#[tokio::test]
async fn control_check_modem_failure_502() -> Result<(), Box<dyn Error>> {
    // Arrange — a server whose modem probe does not answer.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let client = FakeClient::default();
    let reboots = Arc::clone(&client.reboots);
    let shared = shared_with_probes(client, Box::new(DownModemProbes), shutdown.clone());
    let server = start_control(shared, &path, receiver).await?;

    // Act
    let (code, body) = send(&path, "POST", "/v1/check", None).await?;

    // Assert — a 502 modem envelope and no reboot from the manual check.
    assert_eq!(code, 502);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["error"]["type"], Value::from("modem"));
    assert_eq!(reboot_count(&reboots), 0);

    // Act — stop the server.
    shutdown.send(true)?;
    server.finish(&path).await?;
    Ok(())
}

#[tokio::test]
async fn control_reboot_modem_failure_502() -> Result<(), Box<dyn Error>> {
    // Arrange — a server whose reboot call fails.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let client = FakeClient {
        reboot_fails: true,
        ..FakeClient::default()
    };
    let reboots = Arc::clone(&client.reboots);
    let shared = shared_with(client, shutdown.clone());
    let server = start_control(shared, &path, receiver).await?;

    // Act
    let (code, body) = send(&path, "POST", "/v1/reboot", Some(r#"{"confirm":true}"#)).await?;

    // Assert — the failed attempt is recorded once and never retried.
    assert_eq!(code, 502);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["error"]["type"], Value::from("modem"));
    assert_eq!(reboot_count(&reboots), 1);

    // Act — stop the server.
    shutdown.send(true)?;
    server.finish(&path).await?;
    Ok(())
}

#[tokio::test]
async fn control_reload_then_get_shows_value() -> Result<(), Box<dyn Error>> {
    // Arrange — a server that re-reads a temporary file.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let config = valid_config(&dir);
    let config_path = write_config(&dir, &config)?;
    let daemon = Daemon::with_config_path(
        FakeClient::default(),
        FakeProbes,
        config.clone(),
        config_path.clone(),
        shutdown.clone(),
    );
    let server = start_control(daemon.shared(), &path, receiver).await?;

    // Act — change one field in the file, reload, then GET.
    let mut updated = config;
    updated.daemon.interval_secs = 30;
    write_config(&dir, &updated)?;
    let (code, _) = send(&path, "POST", "/v1/reload", None).await?;
    assert_eq!(code, 200);
    let (code, body) = send(&path, "GET", "/v1/config", None).await?;

    // Assert — the live value and the file both carry the new value.
    assert_eq!(code, 200);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["daemon"]["interval_secs"], Value::from(30));
    let text = fs::read_to_string(&config_path)?;
    let parsed = sagemcom_config::load::parse(&text)?;
    assert_eq!(parsed.daemon.interval_secs, 30);

    // Act — stop the server.
    shutdown.send(true)?;
    server.finish(&path).await?;
    Ok(())
}

#[tokio::test]
async fn control_reload_rejected_keeps_the_running_config() -> Result<(), Box<dyn Error>> {
    // Arrange — a server whose file becomes invalid.
    let dir = private_dir()?;
    let path = socket_path(&dir);
    let (shutdown, receiver) = watch::channel(false);
    let config = valid_config(&dir);
    let config_path = write_config(&dir, &config)?;
    let daemon = Daemon::with_config_path(
        FakeClient::default(),
        FakeProbes,
        config.clone(),
        config_path.clone(),
        shutdown.clone(),
    );
    let server = start_control(daemon.shared(), &path, receiver).await?;

    // Act — an invalid interval is rejected before any swap.
    let mut invalid = config.clone();
    invalid.daemon.interval_secs = 0;
    write_config(&dir, &invalid)?;
    let (code, body) = send(&path, "POST", "/v1/reload", None).await?;
    assert_eq!(code, 400);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["error"]["type"], Value::from("validation"));

    // Assert — the live configuration keeps the last good value and the daemon
    // never rewrites the operator's file.
    let (code, body) = send(&path, "GET", "/v1/config", None).await?;
    assert_eq!(code, 200);
    let value: Value = serde_json::from_str(&body)?;
    assert_eq!(value["daemon"]["interval_secs"], Value::from(1));
    let text = fs::read_to_string(&config_path)?;
    assert!(
        text.contains("interval_secs = 0"),
        "the daemon must not rewrite the file: {text}"
    );

    // Act — stop the server.
    shutdown.send(true)?;
    server.finish(&path).await?;
    Ok(())
}

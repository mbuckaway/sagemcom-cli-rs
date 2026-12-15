// SPDX-License-Identifier: MIT

//! Drive the `sagemcom config` group and `sagemcom daemon reload` through the
//! built binary.
//!
//! Every fixture is written with `save::write_atomic`, so each file starts at
//! mode 0600 inside a 0700 directory and the tests assert the same invariants
//! that the operator sees.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use assert_cmd::Command;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use sagemcom_config::{ColorMode, ColorName, Config, HiddenString, load, save, template, validate};
use serde_json::{Value, json};
use tokio::net::UnixListener;

/// Set the password that every fixture config holds.
const FIXTURE_PASSWORD: &str = "fixture-input"; // ggignore — non-secret test fixture
/// Set the fixture app bundle that the doctor resolves.
const FIXTURE_BUNDLE: &str = "/opt/sagemcom-functional-test/libexec/sagemcom/sagemcom-daemon.app";
/// Set the fixture bundle binary that the doctor resolves through the environment.
const FIXTURE_BINARY: &str = "/opt/sagemcom-functional-test/libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon";

/// Build one `sagemcom` command with a private HOME and XDG root.
fn isolated(home: &Path) -> Result<Command, Box<dyn std::error::Error>> {
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home)
        .env("XDG_CACHE_HOME", home);
    Ok(command)
}

/// Return the permission bits of one path.
fn mode(path: &Path) -> Result<u32, Box<dyn std::error::Error>> {
    Ok(std::fs::metadata(path)?.permissions().mode() & 0o777)
}

/// Read one file as text.
fn read(path: &Path) -> Result<String, Box<dyn std::error::Error>> {
    Ok(std::fs::read_to_string(path)?)
}

/// Return one error type from a stderr envelope.
fn error_type(stderr: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(stderr).ok()?;
    value
        .pointer("/error/type")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Build one valid configuration whose socket sits beside the file.
fn sample_config(dir: &Path) -> Config {
    let mut config = Config::default();
    "192.0.2.1".clone_into(&mut config.modem.host);
    "admin".clone_into(&mut config.modem.user);
    config.modem.password = HiddenString::from(FIXTURE_PASSWORD);
    config.control.socket_path = dir.join("daemon.sock").to_string_lossy().into_owned();
    config
}

/// Write one configuration atomically under one path.
fn write_config(path: &Path, config: &Config) -> Result<(), Box<dyn std::error::Error>> {
    save::write_atomic(path, template::render(config).as_bytes())?;
    Ok(())
}

/// Write the macOS grant record beside the socket.
fn write_grant(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    save::write_atomic(
        &dir.join("local-network-grant"),
        format!("v1 1770000000 ca.buckaway.sagemcom-daemon {FIXTURE_BUNDLE}\n").as_bytes(),
    )?;
    Ok(())
}

/// Write both platform service files under one home directory.
fn write_service_files(home: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let launch_agents = home.join("Library/LaunchAgents");
    std::fs::create_dir_all(&launch_agents)?;
    std::fs::write(
        launch_agents.join("ca.buckaway.sagemcom-daemon.plist"),
        "<plist/>\n",
    )?;
    let systemd = home.join(".config/systemd/user");
    std::fs::create_dir_all(&systemd)?;
    std::fs::write(systemd.join("sagemcom-daemon.service"), "[Unit]\n")?;
    Ok(())
}

/// Hold the fake daemon state: the file it reads and the startup config.
struct ReloadState {
    /// Set the configuration file that the CLI rewrites.
    config_path: PathBuf,
    /// Hold the configuration that the daemon started with.
    previous: Config,
}

/// Return the startup fields whose change needs a daemon restart.
fn restart_fields(previous: &Config, updated: &Config) -> Vec<&'static str> {
    let mut fields = Vec::new();
    push_modem(&mut fields, previous, updated);
    push_connection(&mut fields, previous, updated);
    push_control_and_logging(&mut fields, previous, updated);
    fields
}

/// Add the modem fields that changed.
fn push_modem(fields: &mut Vec<&'static str>, previous: &Config, updated: &Config) {
    push_changed(
        fields,
        "modem.host",
        previous.modem.host != updated.modem.host,
    );
    push_changed(
        fields,
        "modem.port",
        previous.modem.port != updated.modem.port,
    );
    push_changed(
        fields,
        "modem.user",
        previous.modem.user != updated.modem.user,
    );
    push_changed(
        fields,
        "modem.password",
        previous.modem.password != updated.modem.password,
    );
    push_changed(
        fields,
        "modem.protocol",
        previous.modem.protocol != updated.modem.protocol,
    );
}

/// Add the connection fields that changed.
fn push_connection(fields: &mut Vec<&'static str>, previous: &Config, updated: &Config) {
    push_changed(
        fields,
        "connection.timeout_secs",
        previous.connection.timeout_secs.to_bits() != updated.connection.timeout_secs.to_bits(),
    );
    push_changed(
        fields,
        "connection.min_request_interval_ms",
        previous.connection.min_request_interval_ms != updated.connection.min_request_interval_ms,
    );
    push_changed(
        fields,
        "connection.ca_cert",
        previous.connection.ca_cert != updated.connection.ca_cert,
    );
    push_changed(
        fields,
        "connection.verify_tls",
        previous.connection.verify_tls != updated.connection.verify_tls,
    );
    push_changed(
        fields,
        "connection.saltrouter_compat",
        previous.connection.saltrouter_compat != updated.connection.saltrouter_compat,
    );
}

/// Add the control and logging fields that changed.
fn push_control_and_logging(fields: &mut Vec<&'static str>, previous: &Config, updated: &Config) {
    push_changed(
        fields,
        "control.socket_path",
        previous.control.socket_path != updated.control.socket_path,
    );
    push_changed(
        fields,
        "logging.file",
        previous.logging.file != updated.logging.file,
    );
    push_changed(
        fields,
        "logging.filter",
        previous.logging.filter != updated.logging.filter,
    );
    push_changed(
        fields,
        "logging.max_bytes",
        previous.logging.max_bytes != updated.logging.max_bytes,
    );
    push_changed(
        fields,
        "logging.max_files",
        previous.logging.max_files != updated.logging.max_files,
    );
}

/// Push one startup field when it changed.
fn push_changed(fields: &mut Vec<&'static str>, name: &'static str, changed: bool) {
    if changed {
        fields.push(name);
    }
}

/// Answer one reload request by reading the rewritten file.
async fn reload(State(state): State<std::sync::Arc<ReloadState>>) -> Response {
    let Ok(text) = std::fs::read_to_string(&state.config_path) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(updated) = load::parse(&text) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let fields = restart_fields(&state.previous, &updated);
    let body = json!({ "restart_required": fields }).to_string();
    ([(CONTENT_TYPE, "application/json")], body).into_response()
}

/// Start the fake daemon on one socket and wait until it is bound.
fn serve_reload(
    socket: &Path,
    config_path: PathBuf,
    previous: Config,
) -> Result<(), Box<dyn std::error::Error>> {
    let state = std::sync::Arc::new(ReloadState {
        config_path,
        previous,
    });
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
                .route("/v1/reload", post(reload))
                .with_state(state);
            let _ = axum::serve(listener, app).await;
        });
    });
    ready_rx.recv()??;
    Ok(())
}

#[test]
fn test_config_init_creates_a_private_file() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let home = tempfile::TempDir::new()?;
    let xdg = home.path().join("xdg");
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", &xdg)
        .args(["config", "init"]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let path = xdg.join("sagemcom").join(template::FILE_NAME);
    assert_eq!(mode(&path)?, 0o600);
    assert_eq!(mode(&xdg.join("sagemcom"))?, 0o700);
    let stdout = String::from_utf8(output.stdout)?;
    assert!(stdout.contains(&path.to_string_lossy().into_owned()));
    assert!(stdout.contains("sagemcom config set modem.host"));
    assert!(stdout.contains("sagemcom config set modem.password --stdin"));
    Ok(())
}

#[test]
fn test_config_init_second_run_without_force_exits_eight() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let home = tempfile::TempDir::new()?;
    let mut first = isolated(home.path())?;
    first.args(["config", "init"]);
    assert_eq!(first.output()?.status.code(), Some(0));
    let mut second = isolated(home.path())?;
    second.args(["--output", "json", "config", "init"]);

    // Act
    let output = second.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(8));
    assert_eq!(error_type(&output.stderr).as_deref(), Some("config"));
    assert!(String::from_utf8(output.stderr)?.contains("--force"));
    Ok(())
}

#[test]
fn test_config_init_force_overwrites() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let home = tempfile::TempDir::new()?;
    let mut first = isolated(home.path())?;
    first.args(["config", "init"]);
    assert_eq!(first.output()?.status.code(), Some(0));
    let mut second = isolated(home.path())?;
    second.args(["config", "init", "--force"]);

    // Act
    let output = second.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    Ok(())
}

#[test]
fn test_config_path_prints_the_resolved_path() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let home = tempfile::TempDir::new()?;
    let xdg = home.path().join("xdg");
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", &xdg)
        .args(["config", "path"]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8(output.stdout)?.contains("(absent)"));
    Ok(())
}

#[test]
fn test_config_set_round_trips_through_the_file() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    write_config(&path, &sample_config(dir.path()))?;
    let mut command = isolated(dir.path())?;
    command.args([
        "--config",
        &path.to_string_lossy(),
        "config",
        "set",
        "modem.host",
        "198.51.100.7",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8(output.stdout)?.contains("modem.host = 198.51.100.7"));
    let loaded = load::parse(&read(&path)?)?;
    assert_eq!(loaded.modem.host, "198.51.100.7");
    Ok(())
}

#[test]
fn test_config_get_prints_a_stored_value() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    write_config(&path, &sample_config(dir.path()))?;
    let mut command = isolated(dir.path())?;
    command.args([
        "--config",
        &path.to_string_lossy(),
        "config",
        "get",
        "modem.host",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8(output.stdout)?, "192.0.2.1\n");
    Ok(())
}

#[test]
fn test_config_set_rejects_an_invalid_value_and_leaves_the_file_identical()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    write_config(&path, &sample_config(dir.path()))?;
    let before = std::fs::read(&path)?;
    let mut command = isolated(dir.path())?;
    command.args([
        "--output",
        "json",
        "--config",
        &path.to_string_lossy(),
        "config",
        "set",
        "daemon.interval_secs",
        "0",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(8));
    assert_eq!(error_type(&output.stderr).as_deref(), Some("config"));
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("daemon.interval_secs"));
    assert!(stderr.contains("1..=86400"));
    assert_eq!(std::fs::read(&path)?, before);
    Ok(())
}

#[test]
fn test_config_set_stdin_sets_the_password() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    write_config(&path, &sample_config(dir.path()))?;
    let mut command = isolated(dir.path())?;
    command
        .args([
            "--config",
            &path.to_string_lossy(),
            "config",
            "set",
            "modem.password",
            "--stdin",
        ])
        .write_stdin("new-secret\n");

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let loaded = load::parse(&read(&path)?)?;
    assert_eq!(loaded.modem.password.expose(), "new-secret");
    assert!(!String::from_utf8(output.stdout)?.contains("new-secret"));
    Ok(())
}

#[test]
fn test_config_set_without_a_daemon_exits_zero() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    write_config(&path, &sample_config(dir.path()))?;
    let mut command = isolated(dir.path())?;
    command.args([
        "--config",
        &path.to_string_lossy(),
        "config",
        "set",
        "modem.host",
        "198.51.100.9",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stderr.as_slice(), b"");
    Ok(())
}

#[test]
fn test_config_set_with_a_live_daemon_reports_restart_required()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    let config = sample_config(dir.path());
    write_config(&path, &config)?;
    serve_reload(
        &dir.path().join("daemon.sock"),
        path.clone(),
        config.clone(),
    )?;
    let mut command = isolated(dir.path())?;
    command.args([
        "--config",
        &path.to_string_lossy(),
        "config",
        "set",
        "modem.host",
        "198.51.100.7",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("restart the daemon to apply"));
    assert!(stderr.contains("modem.host"));
    Ok(())
}

#[test]
fn test_config_set_with_a_live_daemon_applies_a_daemon_value()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    let config = sample_config(dir.path());
    write_config(&path, &config)?;
    serve_reload(
        &dir.path().join("daemon.sock"),
        path.clone(),
        config.clone(),
    )?;
    let mut command = isolated(dir.path())?;
    command.args([
        "--config",
        &path.to_string_lossy(),
        "config",
        "set",
        "daemon.failure_threshold",
        "7",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stderr.as_slice(), b"");
    let loaded = load::parse(&read(&path)?)?;
    assert_eq!(loaded.daemon.failure_threshold, 7);
    Ok(())
}

#[test]
fn test_daemon_reload_reports_restart_required() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    let config = sample_config(dir.path());
    write_config(&path, &config)?;
    serve_reload(
        &dir.path().join("daemon.sock"),
        path.clone(),
        config.clone(),
    )?;
    let mut command = isolated(dir.path())?;
    command.args([
        "--config",
        &path.to_string_lossy(),
        "--output",
        "json",
        "daemon",
        "reload",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(
        value.get("restart_required"),
        Some(&json!([])),
        "an unchanged file needs no restart"
    );
    Ok(())
}

#[test]
fn test_config_migrate_carries_the_old_keys_and_reports_the_dropped()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    std::fs::write(
        dir.path().join("cli.toml"),
        "[modem]\nhost = \"192.0.2.1\"\nuser = \"admin\"\n\n[output]\nformat = \"pretty\"\n\n[tls]\nca_cert = \"/tmp/ca.pem\"\ninsecure = true\n",
    )?;
    std::fs::write(
        dir.path().join("daemon.toml"),
        format!(
            "[daemon]\ninterval_secs = 30\nlegacy_retry_count = 3\n\n[modem]\nport = 8080\n\n[control]\nsocket_path = \"{}\"\n",
            socket.display()
        ),
    )?;
    let env_path = dir.path().join(".env");
    std::fs::write(&env_path, "SAGEMCOM_PASSWORD=fixture-input\n")?;
    let path = dir.path().join(template::FILE_NAME);
    let mut command = isolated(dir.path())?;
    command.args([
        "--config",
        &path.to_string_lossy(),
        "config",
        "migrate",
        "--force",
        "--import-env-file",
        &env_path.to_string_lossy(),
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout)?;
    assert!(stdout.contains("carried"));
    assert!(stdout.contains("modem.host"));
    assert!(stdout.contains("dropped"));
    assert!(stdout.contains("daemon.legacy_retry_count"));
    let migrated = load::parse(&read(&path)?)?;
    assert_eq!(migrated.modem.host, "192.0.2.1");
    assert_eq!(migrated.modem.port, 8080);
    assert_eq!(migrated.daemon.interval_secs, 30);
    assert!(!migrated.connection.verify_tls);
    assert_eq!(migrated.modem.password.expose(), FIXTURE_PASSWORD);
    Ok(())
}

#[test]
fn test_config_doctor_good_config_exits_zero() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let home = tempfile::TempDir::new()?;
    let config_dir = home.path().join("sagemcom");
    let path = config_dir.join(template::FILE_NAME);
    let config = sample_config(&config_dir);
    write_config(&path, &config)?;
    write_grant(&config_dir)?;
    write_service_files(home.path())?;
    let listener = std::os::unix::net::UnixListener::bind(config_dir.join("daemon.sock"))?;
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join(".config"))
        .env("SAGEMCOM_DAEMON_BINARY", FIXTURE_BINARY)
        .args(["--config", &path.to_string_lossy(), "config", "doctor"]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout)?;
    assert!(
        stdout.lines().skip(1).all(|line| line.starts_with("ok")),
        "stdout: {stdout}"
    );
    drop(listener);
    Ok(())
}

#[test]
fn test_config_doctor_loose_mode_exits_eight() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let home = tempfile::TempDir::new()?;
    let config_dir = home.path().join("sagemcom");
    let path = config_dir.join(template::FILE_NAME);
    let config = sample_config(&config_dir);
    write_config(&path, &config)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    write_grant(&config_dir)?;
    write_service_files(home.path())?;
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join(".config"))
        .env("SAGEMCOM_DAEMON_BINARY", FIXTURE_BINARY)
        .args(["--config", &path.to_string_lossy(), "config", "doctor"]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(8));
    assert!(String::from_utf8(output.stdout)?.contains("chmod 600"));
    Ok(())
}

#[test]
fn test_config_migrate_validates_the_imported_password() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let socket = dir.path().join("daemon.sock");
    std::fs::write(
        dir.path().join("daemon.toml"),
        format!(
            "[modem]\nhost = \"192.0.2.1\"\nuser = \"admin\"\n\n[control]\nsocket_path = \"{}\"\n",
            socket.display()
        ),
    )?;
    let env_path = dir.path().join(".env");
    std::fs::write(
        &env_path,
        "UNRELATED_PASSWORD=wrong\nSALTROUTER_PW=fixture-input\n",
    )?;
    let path = dir.path().join(template::FILE_NAME);
    let mut command = isolated(dir.path())?;
    command.args([
        "--config",
        &path.to_string_lossy(),
        "config",
        "migrate",
        "--import-env-file",
        &env_path.to_string_lossy(),
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let migrated = load::parse(&read(&path)?)?;
    validate::validate(&migrated)?;
    assert_eq!(migrated.modem.password.expose(), FIXTURE_PASSWORD);
    Ok(())
}

#[test]
fn test_config_set_after_init_sets_the_host() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let home = tempfile::TempDir::new()?;
    let mut init = isolated(home.path())?;
    init.args(["config", "init"]);
    assert_eq!(init.output()?.status.code(), Some(0));
    let path = home.path().join("sagemcom").join(template::FILE_NAME);
    let mut command = isolated(home.path())?;
    command.args(["config", "set", "modem.host", "192.0.2.1"]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let loaded = load::parse(&read(&path)?)?;
    assert_eq!(loaded.modem.host, "192.0.2.1");
    Ok(())
}

#[test]
fn test_config_set_after_init_completes_the_password() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the host and user are set, and only the password is missing.
    let home = tempfile::TempDir::new()?;
    let mut init = isolated(home.path())?;
    init.args(["config", "init"]);
    assert_eq!(init.output()?.status.code(), Some(0));
    let mut host = isolated(home.path())?;
    host.args(["config", "set", "modem.host", "192.0.2.1"]);
    assert_eq!(host.output()?.status.code(), Some(0));
    let mut user = isolated(home.path())?;
    user.args(["config", "set", "modem.user", "admin"]);
    assert_eq!(user.output()?.status.code(), Some(0));
    let path = home.path().join("sagemcom").join(template::FILE_NAME);
    let mut command = isolated(home.path())?;
    command
        .args(["config", "set", "modem.password", "--stdin"])
        .write_stdin("fixture-input\n");

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let loaded = load::parse(&read(&path)?)?;
    validate::validate(&loaded)?;
    assert_eq!(loaded.modem.password.expose(), FIXTURE_PASSWORD);
    Ok(())
}

#[test]
fn test_config_list_human_piped_prints_key_values_without_ansi()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    write_config(&path, &sample_config(dir.path()))?;
    let mut command = isolated(dir.path())?;
    command.args(["--config", &path.to_string_lossy(), "config", "list"]);

    // Act
    let output = command.output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("modem.host = 192.0.2.1"));
    assert!(stdout.contains("daemon.interval_secs = 60"));
    assert!(!stdout.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_config_get_human_color_always_colors_number_with_flag()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    write_config(&path, &sample_config(dir.path()))?;
    let mut command = isolated(dir.path())?;
    command.args([
        "--color",
        "always",
        "--config",
        &path.to_string_lossy(),
        "config",
        "get",
        "daemon.interval_secs",
    ]);

    // Act
    let output = command.output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("\x1b[93m60\x1b[0m"));
    Ok(())
}

#[test]
fn test_config_get_human_color_always_from_config_file_emits_ansi()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    let mut config = sample_config(dir.path());
    config.output.color = ColorMode::Always;
    write_config(&path, &config)?;
    let mut command = isolated(dir.path())?;
    command.args([
        "--config",
        &path.to_string_lossy(),
        "config",
        "get",
        "daemon.interval_secs",
    ]);

    // Act
    let output = command.output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("\x1b[93m60\x1b[0m"));
    Ok(())
}

#[test]
fn test_config_list_human_color_always_respects_configured_key_color()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    let mut config = sample_config(dir.path());
    config.output.colors.key = ColorName::Red;
    write_config(&path, &config)?;
    let mut command = isolated(dir.path())?;
    command.args([
        "--color",
        "always",
        "--config",
        &path.to_string_lossy(),
        "config",
        "list",
    ]);

    // Act
    let output = command.output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("\x1b[31mmodem.host\x1b[0m"));
    Ok(())
}

#[test]
fn test_config_doctor_human_color_always_colors_ok_lines() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let home = tempfile::TempDir::new()?;
    let config_dir = home.path().join("sagemcom");
    let path = config_dir.join(template::FILE_NAME);
    write_config(&path, &sample_config(&config_dir))?;
    write_grant(&config_dir)?;
    write_service_files(home.path())?;
    let listener = std::os::unix::net::UnixListener::bind(config_dir.join("daemon.sock"))?;
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join(".config"))
        .env("SAGEMCOM_DAEMON_BINARY", FIXTURE_BINARY)
        .args([
            "--color",
            "always",
            "--config",
            &path.to_string_lossy(),
            "config",
            "doctor",
        ]);

    // Act
    let output = command.output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("\x1b[92mok   config file\x1b[0m"));
    drop(listener);
    Ok(())
}

#[test]
fn test_config_doctor_human_color_always_colors_fail_lines()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let home = tempfile::TempDir::new()?;
    let config_dir = home.path().join("sagemcom");
    let path = config_dir.join(template::FILE_NAME);
    write_config(&path, &sample_config(&config_dir))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    write_grant(&config_dir)?;
    write_service_files(home.path())?;
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join(".config"))
        .env("SAGEMCOM_DAEMON_BINARY", FIXTURE_BINARY)
        .args([
            "--color",
            "always",
            "--config",
            &path.to_string_lossy(),
            "config",
            "doctor",
        ]);

    // Act
    let output = command.output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(8));
    assert!(stdout.contains("\x1b[91mFAIL config file mode"));
    Ok(())
}

#[test]
fn test_config_get_human_color_always_respects_configured_string_color()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join(template::FILE_NAME);
    let mut config = sample_config(dir.path());
    config.output.colors.string = ColorName::Red;
    write_config(&path, &config)?;
    let mut command = isolated(dir.path())?;
    command.args([
        "--color",
        "always",
        "--config",
        &path.to_string_lossy(),
        "config",
        "get",
        "modem.host",
    ]);

    // Act
    let output = command.output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("\x1b[31m192.0.2.1\x1b[0m"));
    Ok(())
}

// SPDX-License-Identifier: MIT

//! Process-level startup checks.
//!
//! These tests spawn the built `sagemcom-daemon` binary. The refusing cases
//! that depend on the macOS grant gate are unit tests, because the gate is
//! skipped on Linux and a test may not carry a `cfg` gate. The cases here work
//! on both platforms: a missing configuration exits 8, and a powered-off modem
//! logs a warning and keeps the daemon running.

use std::error::Error;
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sagemcom_config::{Config, HiddenString, template};
use tempfile::TempDir;

/// Set the fixed bundle identifier that the record names.
const BUNDLE_ID: &str = "ca.buckaway.sagemcom-daemon";
/// Set the warning that the powered-off modem must log.
const WARNING: &str = "did not answer at startup";
/// Set the longest wait for the daemon to log its warning.
const WARNING_TIMEOUT: Duration = Duration::from_secs(20);
/// Set the address that the powered-off modem test uses.
const OFFLINE_HOST: &str = "127.0.0.1";
/// Set the closed port that the powered-off modem test uses.
const OFFLINE_PORT: u16 = 1;

/// Build one valid configuration under `root`.
fn sample_config(root: &Path) -> Config {
    let mut config = Config::default();
    OFFLINE_HOST.clone_into(&mut config.modem.host);
    config.modem.port = OFFLINE_PORT;
    "admin".clone_into(&mut config.modem.user);
    config.modem.password = HiddenString::from("hunter2");
    config.control.socket_path = root.join("daemon.sock").to_string_lossy().into_owned();
    config.logging.file = root.join("daemon.log").to_string_lossy().into_owned();
    "info".clone_into(&mut config.logging.filter);
    config
}

/// Write one private configuration and return its path.
fn write_config(root: &Path, config: &Config) -> Result<PathBuf, Box<dyn Error>> {
    let path = root.join("config.toml");
    fs::write(&path, template::render(config))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

/// Build one fake app bundle and its matching grant record.
///
/// The record is ignored on Linux, where the gate is skipped. On macOS it
/// proves that the permission step ran for the bundle that the environment
/// names.
fn write_fake_grant(root: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app");
    let binary = bundle.join("Contents/MacOS/sagemcom-daemon");
    fs::create_dir_all(binary.parent().ok_or("the bundle has a parent")?)?;
    fs::write(&binary, "")?;
    let bundle = bundle.canonicalize()?;
    let epoch = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    fs::write(
        root.join("local-network-grant"),
        format!("v1 {epoch} {BUNDLE_ID} {}\n", bundle.display()),
    )?;
    Ok(binary.canonicalize()?)
}

/// Return the daemon command with the agent variables removed.
fn daemon() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sagemcom-daemon"));
    command
        .env_remove("AGENT")
        .env_remove("SAGEMCOM_ALLOW_AGENT");
    command
}

/// Run the daemon until it logs the startup warning.
///
/// # Errors
///
/// Return an error when the daemon exits before the warning.
fn wait_for_warning(mut child: Child) -> Result<Vec<String>, Box<dyn Error>> {
    let stdout = child.stdout.take().ok_or("the daemon stdout is piped")?;
    let (sender, receiver) = mpsc::channel();
    let reader = thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + WARNING_TIMEOUT;
    let mut lines = Vec::new();
    let mut seen = false;
    while Instant::now() < deadline {
        match receiver.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                let warning = line.contains(WARNING);
                lines.push(line);
                if warning {
                    seen = true;
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if child.try_wait()?.is_some() {
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    child.kill().ok();
    let output = child.wait_with_output()?;
    reader.join().ok();
    if seen {
        return Ok(lines);
    }
    Err(format!(
        "the daemon did not log {WARNING}; stdout: {lines:#?}; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    )
    .into())
}

#[test]
fn test_startup_missing_config_exits_eight() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let config = dir.path().join("absent.toml");

    // Act
    let output = daemon().arg("--config").arg(&config).output()?;

    // Assert
    assert_eq!(output.status.code(), Some(8));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("does not exist"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_startup_empty_host_exits_eight() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
    let mut config = sample_config(&root);
    config.modem.host = String::new();
    let path = write_config(&root, &config)?;

    // Act
    let output = daemon().arg("--config").arg(&path).output()?;

    // Assert
    assert_eq!(output.status.code(), Some(8));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("modem.host"), "stderr: {stderr}");
    assert!(
        stderr.contains("sagemcom config set modem.host"),
        "stderr: {stderr}"
    );
    Ok(())
}

#[test]
fn test_startup_powered_off_modem_warns_and_keeps_running() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
    let path = write_config(&root, &sample_config(&root))?;
    let binary = write_fake_grant(&root)?;
    let child = daemon()
        .arg("--config")
        .arg(&path)
        .env("HOME", &root)
        .env("SAGEMCOM_DAEMON_BINARY", &binary)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    // Act
    let lines = wait_for_warning(child)?;

    // Assert — the daemon started and warned instead of exiting.
    let warning = lines.last().ok_or("a warning line")?;
    assert!(
        warning.contains(&format!("{OFFLINE_HOST}:{OFFLINE_PORT}")),
        "warning: {warning}"
    );
    assert!(warning.contains("may be off"), "warning: {warning}");
    assert!(warning.contains("unreachable"), "warning: {warning}");
    assert!(
        warning.contains("Local Network permission"),
        "warning: {warning}"
    );
    Ok(())
}

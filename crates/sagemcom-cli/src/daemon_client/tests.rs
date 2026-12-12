// SPDX-License-Identifier: MIT

//! Unit tests for the daemon client and socket discovery.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::json;

use super::{
    DaemonError, DaemonKind, Platform, current_platform, decode_response, default_socket_path,
    resolve_socket_path,
};

/// Keep each temporary directory name unique within the process.
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// Hold one temporary directory that removes itself on drop.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Result<Self, std::io::Error> {
        let unique = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "sagemcom-cli-daemon-{}-{label}-{unique}",
            std::process::id()
        ));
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

/// Return an environment lookup over the given key-value pairs.
fn env_with<'a, const N: usize>(
    pairs: [(&'a str, &'a str); N],
) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| {
        pairs
            .iter()
            .find(|pair| pair.0 == name)
            .map(|pair| pair.1.to_owned())
    }
}

/// Write one `daemon.toml` under `<root>/sagemcom` and return its path.
fn write_daemon_toml(root: &Path, text: &str) -> Result<PathBuf, std::io::Error> {
    let dir = root.join("sagemcom");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("daemon.toml");
    std::fs::write(&path, text)?;
    Ok(path)
}

#[test]
fn daemon_socket_flag_wins() {
    // Arrange
    let flag = Path::new("/run/sagemcom-daemon.sock");
    let env = env_with([("HOME", "/home/operator")]);

    // Act
    let result = resolve_socket_path(Some(flag), &env);

    // Assert
    assert_eq!(result, Ok(PathBuf::from("/run/sagemcom-daemon.sock")));
}

#[test]
fn daemon_socket_from_toml() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("from-toml")?;
    write_daemon_toml(
        dir.path(),
        "[control]\nsocket_path = \"/run/sagemcom-daemon.sock\"\n",
    )?;
    let xdg = dir.path().to_string_lossy().into_owned();
    let env = env_with([("XDG_CONFIG_HOME", xdg.as_str())]);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert_eq!(result, Ok(PathBuf::from("/run/sagemcom-daemon.sock")));
    Ok(())
}

#[test]
fn daemon_socket_from_toml_under_home() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("home-toml")?;
    let home = dir.path().join("home");
    write_daemon_toml(
        &home.join(".config"),
        "[control]\nsocket_path = \"/run/from-home.sock\"\n",
    )?;
    let home_text = home.to_string_lossy().into_owned();
    let env = env_with([("HOME", home_text.as_str())]);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert_eq!(result, Ok(PathBuf::from("/run/from-home.sock")));
    Ok(())
}

#[test]
fn daemon_socket_empty_xdg_falls_back_to_home() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("empty-xdg")?;
    let home = dir.path().join("home");
    write_daemon_toml(
        &home.join(".config"),
        "[control]\nsocket_path = \"/run/from-empty-xdg.sock\"\n",
    )?;
    let home_text = home.to_string_lossy().into_owned();
    let env = env_with([("XDG_CONFIG_HOME", ""), ("HOME", home_text.as_str())]);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert_eq!(result, Ok(PathBuf::from("/run/from-empty-xdg.sock")));
    Ok(())
}

#[test]
fn daemon_socket_toml_without_control_falls_through() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("without-control")?;
    write_daemon_toml(dir.path(), "[daemon]\ninterval_secs = 30\n")?;
    let xdg = dir.path().to_string_lossy().into_owned();
    let home = dir.path().join("home").to_string_lossy().into_owned();
    let env = env_with([("XDG_CONFIG_HOME", xdg.as_str()), ("HOME", home.as_str())]);
    let expected = default_socket_path(current_platform(), &env);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert_eq!(result, Ok(expected));
    Ok(())
}

#[test]
fn daemon_socket_toml_control_without_socket_falls_through()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("empty-control")?;
    write_daemon_toml(dir.path(), "[control]\n")?;
    let xdg = dir.path().to_string_lossy().into_owned();
    let home = dir.path().join("home").to_string_lossy().into_owned();
    let env = env_with([("XDG_CONFIG_HOME", xdg.as_str()), ("HOME", home.as_str())]);
    let expected = default_socket_path(current_platform(), &env);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert_eq!(result, Ok(expected));
    Ok(())
}

#[test]
fn daemon_toml_unknown_control_key_is_usage() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a typo under [control] must not fall back to another socket.
    let dir = TempDir::new("unknown-control")?;
    write_daemon_toml(dir.path(), "[control]\nsocketpath = \"/tmp/wrong.sock\"\n")?;
    let xdg = dir.path().to_string_lossy().into_owned();
    let home = dir.path().join("home").to_string_lossy().into_owned();
    let env = env_with([("XDG_CONFIG_HOME", xdg.as_str()), ("HOME", home.as_str())]);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert!(matches!(result, Err(DaemonError::Discovery { .. })));
    Ok(())
}

#[test]
fn daemon_toml_control_not_a_table_is_usage() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a scalar control value is a malformed file.
    let dir = TempDir::new("scalar-control")?;
    write_daemon_toml(dir.path(), "control = \"/tmp/wrong.sock\"\n")?;
    let xdg = dir.path().to_string_lossy().into_owned();
    let home = dir.path().join("home").to_string_lossy().into_owned();
    let env = env_with([("XDG_CONFIG_HOME", xdg.as_str()), ("HOME", home.as_str())]);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert!(matches!(result, Err(DaemonError::Discovery { .. })));
    Ok(())
}

#[test]
fn daemon_socket_missing_toml_falls_through() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("missing-toml")?;
    let xdg = dir.path().to_string_lossy().into_owned();
    let env = env_with([("XDG_CONFIG_HOME", xdg.as_str())]);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert_eq!(result, Ok(PathBuf::from("/tmp/sagemcom-daemon.sock")));
    Ok(())
}

#[test]
fn daemon_toml_malformed_is_usage() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("malformed")?;
    let path = write_daemon_toml(dir.path(), "[control\nsocket_path = \"x\"\n")?;
    let xdg = dir.path().to_string_lossy().into_owned();
    let env = env_with([("XDG_CONFIG_HOME", xdg.as_str())]);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert!(
        matches!(result, Err(DaemonError::Discovery { path: ref found, .. }) if found == &path)
    );
    Ok(())
}

#[test]
fn daemon_toml_read_error_is_usage() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("read-error")?;
    let blocker = dir.path().join("sagemcom");
    std::fs::write(&blocker, "not a directory")?;
    let expected = blocker.join("daemon.toml");
    let xdg = dir.path().to_string_lossy().into_owned();
    let env = env_with([("XDG_CONFIG_HOME", xdg.as_str())]);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert!(
        matches!(result, Err(DaemonError::Discovery { path: ref found, .. }) if found == &expected)
    );
    Ok(())
}

#[test]
fn daemon_socket_no_home_uses_tmp() {
    // Arrange
    let env = env_with([]);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert_eq!(result, Ok(PathBuf::from("/tmp/sagemcom-daemon.sock")));
}

#[test]
fn daemon_socket_empty_home_uses_tmp() {
    // Arrange
    let env = env_with([("HOME", "")]);

    // Act
    let result = resolve_socket_path(None, &env);

    // Assert
    assert_eq!(result, Ok(PathBuf::from("/tmp/sagemcom-daemon.sock")));
}

#[test]
fn daemon_socket_platform_default_macos() {
    // Arrange
    let env = env_with([("HOME", "/Users/operator")]);

    // Act
    let result = default_socket_path(Platform::MacOs, &env);

    // Assert
    assert_eq!(
        result,
        PathBuf::from("/Users/operator/Library/Application Support/sagemcom/daemon.sock")
    );
}

#[test]
fn daemon_socket_platform_default_macos_without_home() {
    // Arrange
    let env = env_with([]);

    // Act
    let result = default_socket_path(Platform::MacOs, &env);

    // Assert
    assert_eq!(result, PathBuf::from("/tmp/sagemcom-daemon.sock"));
}

#[test]
fn daemon_socket_platform_default_linux() {
    // Arrange
    let env = env_with([
        ("XDG_RUNTIME_DIR", "/run/user/501"),
        ("HOME", "/home/operator"),
    ]);

    // Act
    let result = default_socket_path(Platform::Linux, &env);

    // Assert
    assert_eq!(result, PathBuf::from("/run/user/501/sagemcom-daemon.sock"));
}

#[test]
fn daemon_socket_platform_default_linux_without_runtime_dir() {
    // Arrange
    let env = env_with([("XDG_RUNTIME_DIR", ""), ("HOME", "/home/operator")]);

    // Act
    let result = default_socket_path(Platform::Linux, &env);

    // Assert
    assert_eq!(
        result,
        PathBuf::from("/home/operator/.local/state/sagemcom/daemon.sock")
    );
}

#[test]
fn daemon_socket_platform_default_linux_without_home_or_runtime() {
    // Arrange
    let env = env_with([]);

    // Act
    let result = default_socket_path(Platform::Linux, &env);

    // Assert
    assert_eq!(result, PathBuf::from("/tmp/sagemcom-daemon.sock"));
}

#[test]
fn daemon_error_kind_maps_the_vocabulary() {
    // Arrange
    let wire = [
        "validation",
        "busy",
        "cap",
        "modem",
        "stuck",
        "internal",
        "forbidden",
    ];

    // Act
    let kinds: Vec<DaemonKind> = wire
        .iter()
        .map(|name| DaemonKind::from_wire(name))
        .collect();

    // Assert
    assert_eq!(
        kinds,
        vec![
            DaemonKind::Validation,
            DaemonKind::Busy,
            DaemonKind::Cap,
            DaemonKind::Modem,
            DaemonKind::Stuck,
            DaemonKind::Internal,
            DaemonKind::Forbidden,
        ]
    );
}

#[test]
fn daemon_error_kind_renders_the_vocabulary() {
    // Arrange
    let kinds = [
        DaemonKind::Validation,
        DaemonKind::Busy,
        DaemonKind::Cap,
        DaemonKind::Modem,
        DaemonKind::Stuck,
        DaemonKind::Internal,
        DaemonKind::Forbidden,
    ];

    // Act
    let wire: Vec<&str> = kinds.iter().map(|kind| kind.as_str()).collect();

    // Assert
    assert_eq!(
        wire,
        vec![
            "validation",
            "busy",
            "cap",
            "modem",
            "stuck",
            "internal",
            "forbidden"
        ]
    );
}

#[test]
fn daemon_error_unknown_kind_is_internal() {
    // Arrange
    let wire = "teapot";

    // Act
    let kind = DaemonKind::from_wire(wire);

    // Assert
    assert_eq!(kind, DaemonKind::Internal);
}

#[test]
fn daemon_response_success_body_is_json() {
    // Arrange
    let body = br#"{"uptime_secs":12}"#;

    // Act
    let result = decode_response(200, body);

    // Assert
    assert_eq!(result, Ok(json!({"uptime_secs": 12})));
}

#[test]
fn daemon_response_success_non_json_is_malformed() {
    // Arrange
    let body = b"<html>not json</html>";

    // Act
    let result = decode_response(200, body);

    // Assert
    assert_eq!(result, Err(DaemonError::Malformed));
}

#[test]
fn daemon_response_error_envelope_keeps_field() {
    // Arrange
    let body = br#"{"error":{"type":"validation","message":"daemon.interval_secs must be > 0","field":"daemon.interval_secs"}}"#;

    // Act
    let result = decode_response(400, body);

    // Assert
    assert_eq!(
        result,
        Err(DaemonError::Response {
            status: 400,
            kind: DaemonKind::Validation,
            message: "daemon.interval_secs must be > 0".to_owned(),
            field: Some("daemon.interval_secs".to_owned()),
        })
    );
}

#[test]
fn daemon_response_error_envelope_without_field() {
    // Arrange
    let body = br#"{"error":{"type":"busy","message":"a check is running"}}"#;

    // Act
    let result = decode_response(409, body);

    // Assert
    assert_eq!(
        result,
        Err(DaemonError::Response {
            status: 409,
            kind: DaemonKind::Busy,
            message: "a check is running".to_owned(),
            field: None,
        })
    );
}

#[test]
fn daemon_response_error_non_json_is_malformed() {
    // Arrange
    let body = b"internal explosion";

    // Act
    let result = decode_response(500, body);

    // Assert
    assert_eq!(result, Err(DaemonError::Malformed));
}

#[test]
fn daemon_response_error_wrong_shape_is_malformed() {
    // Arrange
    let body = br#"{"message":"boom"}"#;

    // Act
    let result = decode_response(502, body);

    // Assert
    assert_eq!(result, Err(DaemonError::Malformed));
}

#[test]
fn daemon_response_error_stuck_is_not_internal() {
    // Arrange — the daemon refuses a check while the modem is quarantined.
    let body = br#"{"error":{"type":"stuck","message":"the modem API is stuck; power-cycle it or wait for the stuck cooldown"}}"#;

    // Act
    let result = decode_response(409, body);

    // Assert — the kind stays `stuck`, not `internal`.
    assert_eq!(
        result,
        Err(DaemonError::Response {
            status: 409,
            kind: DaemonKind::Stuck,
            message: "the modem API is stuck; power-cycle it or wait for the stuck cooldown"
                .to_owned(),
            field: None,
        })
    );
}

#[test]
fn daemon_response_error_unknown_kind_is_internal() {
    // Arrange
    let body = br#"{"error":{"type":"teapot","message":"short and stout"}}"#;

    // Act
    let result = decode_response(500, body);

    // Assert
    assert_eq!(
        result,
        Err(DaemonError::Response {
            status: 500,
            kind: DaemonKind::Internal,
            message: "short and stout".to_owned(),
            field: None,
        })
    );
}

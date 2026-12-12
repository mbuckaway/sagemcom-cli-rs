// SPDX-License-Identifier: MIT

//! Unit tests for the daemon client and socket discovery.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sagemcom_config::paths::{Platform, default_socket_path};
use sagemcom_config::{Config, load, template};
use serde_json::json;

use super::{DaemonError, DaemonKind, decode_response, resolve_socket_path};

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

/// Write one `config.toml` under `<root>` and return its path.
fn write_config_file(root: &Path, socket_path: &str) -> Result<PathBuf, std::io::Error> {
    let mut config = Config::default();
    config.control.socket_path = socket_path.to_owned();
    let path = root.join(template::FILE_NAME);
    std::fs::write(&path, template::render(&config))?;
    Ok(path)
}

/// Read one configuration file and return the socket path it names.
fn socket_path_from_config(path: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string(path)?;
    let config = load::parse(&text)?;
    Ok(config.control.socket_path)
}

#[test]
fn daemon_socket_from_config_file() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the CLI loads one config.toml; its control.socket_path wins.
    let dir = TempDir::new("from-config")?;
    let path = write_config_file(dir.path(), "/run/sagemcom-daemon.sock")?;
    let socket_path = socket_path_from_config(&path)?;
    let env = env_with([("HOME", "/home/operator")]);

    // Act
    let result = resolve_socket_path(&socket_path, &env);

    // Assert
    assert_eq!(result, Ok(PathBuf::from("/run/sagemcom-daemon.sock")));
    Ok(())
}

#[test]
fn daemon_socket_from_config_file_under_home() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("home-config")?;
    let path = write_config_file(dir.path(), "/run/from-home.sock")?;
    let socket_path = socket_path_from_config(&path)?;
    let home_text = dir.path().to_string_lossy().into_owned();
    let env = env_with([("HOME", home_text.as_str())]);

    // Act
    let result = resolve_socket_path(&socket_path, &env);

    // Assert
    assert_eq!(result, Ok(PathBuf::from("/run/from-home.sock")));
    Ok(())
}

#[test]
fn daemon_socket_empty_config_value_falls_through() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("empty-control")?;
    let path = write_config_file(dir.path(), "")?;
    let socket_path = socket_path_from_config(&path)?;
    let home = dir.path().join("home");
    let home_text = home.to_string_lossy().into_owned();
    let env = env_with([("HOME", home_text.as_str())]);
    let expected = default_socket_path(Platform::current(), Some(Path::new(&home_text)), None)
        .ok_or("the home directory resolves a socket path")?;

    // Act
    let result = resolve_socket_path(&socket_path, &env);

    // Assert
    assert_eq!(result, Ok(expected));
    Ok(())
}

#[test]
fn daemon_socket_empty_config_without_home_is_missing() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempDir::new("empty-without-home")?;
    let path = write_config_file(dir.path(), "")?;
    let socket_path = socket_path_from_config(&path)?;
    let env = env_with([]);

    // Act
    let result = resolve_socket_path(&socket_path, &env);

    // Assert
    assert_eq!(result, Err(DaemonError::SocketPathMissing));
    Ok(())
}

#[test]
fn daemon_socket_no_home_is_missing() {
    // Arrange
    let env = env_with([]);

    // Act
    let result = resolve_socket_path("", &env);

    // Assert
    assert_eq!(result, Err(DaemonError::SocketPathMissing));
}

#[test]
fn daemon_socket_empty_home_is_missing() {
    // Arrange
    let env = env_with([("HOME", "")]);

    // Act
    let result = resolve_socket_path("", &env);

    // Assert
    assert_eq!(result, Err(DaemonError::SocketPathMissing));
}

#[test]
fn daemon_socket_platform_default_macos() {
    // Act
    let result = default_socket_path(Platform::MacOs, Some(Path::new("/Users/operator")), None);

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from(
            "/Users/operator/Library/Application Support/sagemcom/daemon.sock"
        ))
    );
}

#[test]
fn daemon_socket_platform_default_macos_without_home() {
    // Act
    let result = default_socket_path(Platform::MacOs, None, None);

    // Assert
    assert_eq!(result, None);
}

#[test]
fn daemon_socket_platform_default_linux() {
    // Act
    let result = default_socket_path(Platform::Linux, None, Some("/run/user/501"));

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/run/user/501/sagemcom-daemon.sock"))
    );
}

#[test]
fn daemon_socket_platform_default_linux_without_runtime_dir() {
    // Act
    let result = default_socket_path(Platform::Linux, Some(Path::new("/home/operator")), Some(""));

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from(
            "/home/operator/.local/state/sagemcom/daemon.sock"
        ))
    );
}

#[test]
fn daemon_socket_platform_default_linux_without_home_or_runtime() {
    // Act
    let result = default_socket_path(Platform::Linux, None, None);

    // Assert
    assert_eq!(result, None);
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

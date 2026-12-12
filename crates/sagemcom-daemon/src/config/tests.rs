// SPDX-License-Identifier: MIT

//! Unit tests for the one `config.toml` loader.

use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sagemcom_config::paths::Platform;
use sagemcom_config::{Config, HiddenString, template};
use secrecy::ExposeSecret;
use tempfile::TempDir;

use super::{
    ConfigError, default_config_path, home_path, load_config, prepare, reload_config,
    resolve_config_path, resolve_socket_path, restart_required,
};

/// Return no environment value.
fn no_env(_key: &str) -> Option<String> {
    None
}

/// Build an environment lookup from one explicit table.
fn env(pairs: Vec<(&'static str, String)>) -> impl Fn(&str) -> Option<String> {
    move |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.clone())
    }
}

/// Build a valid configuration that names a socket in the temporary directory.
fn valid_config(dir: &Path) -> Config {
    let mut config = Config::default();
    config.modem.host = "192.168.1.1".to_owned();
    config.modem.user = "admin".to_owned();
    config.modem.password = HiddenString::from("hunter2");
    config.control.socket_path = dir.join("daemon.sock").to_string_lossy().into_owned();
    config
}

/// Write one configuration with mode 0600 and return its path.
fn write_config(dir: &Path, config: &Config) -> Result<PathBuf, Box<dyn Error>> {
    let path = dir.join("config.toml");
    fs::write(&path, template::render(config))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

/// Write one valid configuration with mode 0600 and return its path.
fn valid_file(dir: &TempDir) -> Result<(PathBuf, Config), Box<dyn Error>> {
    let config = valid_config(dir.path());
    let path = write_config(dir.path(), &config)?;
    Ok((path, config))
}

/// Write one file with the given body and mode.
#[expect(
    clippy::too_many_arguments,
    reason = "the test helper spells one file write"
)]
fn write_mode(dir: &Path, name: &str, body: &str, mode: u32) -> Result<PathBuf, Box<dyn Error>> {
    let path = dir.join(name);
    fs::write(&path, body)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(mode))?;
    Ok(path)
}

#[test]
fn test_config_resolve_config_path_flag_wins() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let flag = dir.path().join("explicit.toml");

    // Act
    let result = resolve_config_path(Some(&flag), &no_env);

    // Assert
    assert_eq!(result, Some(flag));
    Ok(())
}

#[test]
fn test_config_resolve_config_path_uses_xdg_config_home() {
    // Arrange
    let env = env(vec![("XDG_CONFIG_HOME", "/xdg/config".to_owned())]);

    // Act
    let result = default_config_path(&env);

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/xdg/config/sagemcom/config.toml"))
    );
}

#[test]
fn test_config_resolve_config_path_ignores_empty_xdg_config_home() {
    // Arrange
    let env = env(vec![
        ("XDG_CONFIG_HOME", String::new()),
        ("HOME", "/home/ada".to_owned()),
    ]);

    // Act
    let result = default_config_path(&env);

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/home/ada/.config/sagemcom/config.toml"))
    );
}

#[test]
fn test_config_resolve_config_path_falls_back_to_home() {
    // Arrange
    let env = env(vec![("HOME", "/home/ada".to_owned())]);

    // Act
    let result = default_config_path(&env);

    // Assert
    assert_eq!(
        result,
        Some(PathBuf::from("/home/ada/.config/sagemcom/config.toml"))
    );
}

#[test]
fn test_config_resolve_config_path_without_home_is_none() {
    // Act
    let result = default_config_path(&no_env);

    // Assert
    assert_eq!(result, None);
}

#[test]
fn test_config_home_path_empty_value_is_none() {
    // Arrange
    let env = env(vec![("HOME", String::new())]);

    // Act
    let result = home_path(&env);

    // Assert
    assert_eq!(result, None);
}

#[test]
fn test_config_load_accepts_a_private_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (path, expected) = valid_file(&dir)?;

    // Act
    let config = load_config(&path)?;

    // Assert
    assert_eq!(config, expected);
    Ok(())
}

#[test]
fn test_config_load_group_readable_file_is_loose() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_mode(dir.path(), "config.toml", "ignored", 0o640)?;

    // Act
    let error = load_config(&path).expect_err("a group-readable file is rejected");

    // Assert
    assert!(matches!(error, ConfigError::Loose { mode: 0o640, .. }));
    assert!(error.to_string().contains("chmod 600"));
    Ok(())
}

#[test]
fn test_config_load_other_writable_file_is_loose() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_mode(dir.path(), "config.toml", "ignored", 0o602)?;

    // Act
    let error = load_config(&path).expect_err("an other-writable file is rejected");

    // Assert
    assert!(matches!(error, ConfigError::Loose { mode: 0o602, .. }));
    Ok(())
}

#[test]
fn test_config_load_missing_file_is_missing() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("absent.toml");

    // Act
    let error = load_config(&path).expect_err("a missing file is fatal");

    // Assert
    assert!(matches!(error, ConfigError::Missing { .. }));
    assert!(error.to_string().contains("sagemcom config set modem.host"));
    Ok(())
}

#[test]
fn test_config_load_directory_is_not_a_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;

    // Act
    let error = load_config(dir.path()).expect_err("a directory is not a regular file");

    // Assert
    assert!(matches!(error, ConfigError::NotAFile { .. }));
    Ok(())
}

#[test]
fn test_config_load_unknown_key_names_the_key_and_fix() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let body = format!("{}bogus = 1\n", template::render(&valid_config(dir.path())));
    let path = write_mode(dir.path(), "config.toml", &body, 0o600)?;

    // Act
    let error = load_config(&path).expect_err("an unknown key is a parse error");

    // Assert
    assert!(matches!(error, ConfigError::Parse { .. }));
    let message = error.to_string();
    assert!(message.contains("logging.bogus"), "message: {message}");
    assert!(
        message.contains("sagemcom config set"),
        "message: {message}"
    );
    Ok(())
}

#[test]
fn test_config_load_unknown_section_names_the_section() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let body = format!(
        "{}[bogus]\nvalue = 1\n",
        template::render(&valid_config(dir.path()))
    );
    let path = write_mode(dir.path(), "config.toml", &body, 0o600)?;

    // Act
    let error = load_config(&path).expect_err("an unknown section is a parse error");

    // Assert
    assert!(matches!(error, ConfigError::Parse { .. }));
    assert!(
        error
            .to_string()
            .contains("unknown configuration section `bogus`"),
        "message: {error}"
    );
    Ok(())
}

#[test]
fn test_config_load_unsupported_version_is_parse_error() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let body = template::render(&valid_config(dir.path()))
        .replace("schema_version = 1", "schema_version = 2");
    let path = write_mode(dir.path(), "config.toml", &body, 0o600)?;

    // Act
    let error = load_config(&path).expect_err("an unsupported version is a parse error");

    // Assert
    assert!(matches!(error, ConfigError::Parse { .. }));
    assert!(
        error.to_string().contains("unsupported schema_version 2"),
        "message: {error}"
    );
    Ok(())
}

#[test]
fn test_config_load_missing_section_names_the_key() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_mode(dir.path(), "config.toml", "schema_version = 1\n", 0o600)?;

    // Act
    let error = load_config(&path).expect_err("a missing section is a parse error");

    // Assert
    assert!(matches!(error, ConfigError::Parse { .. }));
    assert!(
        error
            .to_string()
            .contains("missing configuration key `modem`"),
        "message: {error}"
    );
    Ok(())
}

#[test]
fn test_config_load_public_socket_parent_is_validation_error() -> Result<(), Box<dyn Error>> {
    // Arrange — a group- and other-writable socket parent.
    let dir = TempDir::new()?;
    let public = dir.path().join("public");
    fs::create_dir(&public)?;
    fs::set_permissions(&public, fs::Permissions::from_mode(0o777))?;
    let mut config = valid_config(dir.path());
    config.control.socket_path = public.join("daemon.sock").to_string_lossy().into_owned();
    let path = write_config(dir.path(), &config)?;

    // Act
    let error = load_config(&path).expect_err("a public socket parent fails validation");

    // Assert
    assert!(matches!(error, ConfigError::Validate { .. }));
    assert!(error.to_string().contains("chmod go-w"), "message: {error}");
    Ok(())
}

#[test]
fn test_config_load_malformed_toml_is_parse_error() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_mode(dir.path(), "config.toml", "not = [toml", 0o600)?;

    // Act
    let error = load_config(&path).expect_err("malformed TOML is a parse error");

    // Assert
    assert!(matches!(error, ConfigError::Parse { .. }));
    assert!(error.to_string().contains("invalid TOML"));
    Ok(())
}

#[test]
fn test_config_load_invalid_port_names_the_key_and_fix() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.port = 0;
    let path = write_config(dir.path(), &config)?;

    // Act
    let error = load_config(&path).expect_err("port zero fails validation");

    // Assert
    assert!(matches!(error, ConfigError::Validate { .. }));
    let message = error.to_string();
    assert!(message.contains("modem.port"), "message: {message}");
    assert!(
        message.contains("sagemcom config set modem.port"),
        "message: {message}"
    );
    Ok(())
}

#[test]
fn test_config_load_empty_host_names_the_key_and_fix() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.host = String::new();
    let path = write_config(dir.path(), &config)?;

    // Act
    let error = load_config(&path).expect_err("an empty host fails validation");

    // Assert
    assert!(matches!(error, ConfigError::Validate { .. }));
    let message = error.to_string();
    assert!(message.contains("modem.host"), "message: {message}");
    assert!(
        message.contains("sagemcom config set modem.host"),
        "message: {message}"
    );
    Ok(())
}

#[test]
fn test_config_load_empty_password_names_stdin_fix() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.modem.password = HiddenString::from("");
    let path = write_config(dir.path(), &config)?;

    // Act
    let error = load_config(&path).expect_err("an empty password fails validation");

    // Assert
    assert!(matches!(error, ConfigError::Validate { .. }));
    let message = error.to_string();
    assert!(message.contains("modem.password"), "message: {message}");
    assert!(
        message.contains("sagemcom config set modem.password --stdin"),
        "message: {message}"
    );
    Ok(())
}

#[test]
fn test_config_prepare_returns_the_config_password_and_path() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (path, expected) = valid_file(&dir)?;

    // Act
    let prepared = prepare(Some(&path), &no_env)?;

    // Assert
    assert_eq!(prepared.path, path);
    assert_eq!(prepared.config, expected);
    assert_eq!(prepared.password.expose_secret(), "hunter2");
    Ok(())
}

#[test]
fn test_config_prepare_reports_the_platform() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let (path, _expected) = valid_file(&dir)?;

    // Act
    let prepared = prepare(Some(&path), &no_env)?;

    // Assert
    assert_eq!(prepared.platform, Platform::current());
    Ok(())
}

#[test]
fn test_config_prepare_without_a_path_is_path_error() {
    // Act
    let error = prepare(None, &no_env).expect_err("no path can be resolved");

    // Assert
    assert!(matches!(error, ConfigError::Path));
    assert!(error.to_string().contains("--config"));
}

#[test]
fn test_config_resolve_socket_path_keeps_a_configured_path() {
    // Arrange
    let mut config = Config::default();
    config.control.socket_path = "/run/sagemcom/daemon.sock".to_owned();

    // Act
    let result = resolve_socket_path(&config, &no_env);

    // Assert
    assert_eq!(result, Ok(PathBuf::from("/run/sagemcom/daemon.sock")));
}

#[test]
fn test_config_resolve_socket_path_uses_the_platform_default() {
    // Arrange
    let config = Config::default();
    let env = env(vec![("HOME", "/home/ada".to_owned())]);
    let expected = sagemcom_config::paths::default_socket_path(
        Platform::current(),
        Some(Path::new("/home/ada")),
        None,
    );

    // Act
    let result = resolve_socket_path(&config, &env);

    // Assert
    assert_eq!(result, Ok(expected.expect("the default socket resolves")));
}

#[test]
fn test_config_resolve_socket_path_without_any_root_is_socket_path_error() {
    // Arrange
    let config = Config::default();

    // Act
    let error = resolve_socket_path(&config, &no_env)
        .expect_err("no home or runtime directory resolves a default");

    // Assert
    assert!(matches!(error, ConfigError::SocketPath));
    assert!(error.to_string().contains("control.socket_path"));
}

#[test]
fn test_config_reload_config_resolves_an_empty_socket_path() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let mut config = valid_config(dir.path());
    config.control.socket_path = String::new();
    let path = write_config(dir.path(), &config)?;
    let env = env(vec![("HOME", "/home/ada".to_owned())]);
    let expected = sagemcom_config::paths::default_socket_path(
        Platform::current(),
        Some(Path::new("/home/ada")),
        None,
    )
    .expect("the default socket resolves");

    // Act
    let loaded = reload_config(&path, &env)?;

    // Assert
    assert_eq!(
        loaded.control.socket_path,
        expected.to_string_lossy().into_owned()
    );
    Ok(())
}

#[test]
fn test_config_restart_required_is_empty_when_unchanged() {
    // Arrange
    let config = valid_config(Path::new("/tmp"));

    // Act
    let fields = restart_required(&config, &config);

    // Assert
    assert_eq!(fields, Vec::<&str>::new());
}

#[test]
fn test_config_restart_required_lists_modem_changes() {
    // Arrange
    let previous = valid_config(Path::new("/tmp"));
    let mut updated = previous.clone();
    updated.modem.host = "192.168.1.2".to_owned();
    updated.modem.password = HiddenString::from("other");

    // Act
    let fields = restart_required(&previous, &updated);

    // Assert
    assert_eq!(fields, vec!["modem.host", "modem.password"]);
}

#[test]
fn test_config_restart_required_lists_connection_control_and_logging() {
    // Arrange
    let previous = valid_config(Path::new("/tmp"));
    let mut updated = previous.clone();
    updated.connection.verify_tls = false;
    updated.control.socket_path = "/run/other.sock".to_owned();
    updated.logging.max_files = 9;

    // Act
    let fields = restart_required(&previous, &updated);

    // Assert
    assert_eq!(
        fields,
        vec![
            "connection.verify_tls",
            "control.socket_path",
            "logging.max_files"
        ]
    );
}

#[test]
fn test_config_restart_required_ignores_daemon_and_probes() {
    // Arrange
    let previous = valid_config(Path::new("/tmp"));
    let mut updated = previous.clone();
    updated.daemon.interval_secs = 5;
    updated.daemon.failure_threshold = 9;
    updated.probes.sites = vec!["https://example.net".to_owned()];

    // Act
    let fields = restart_required(&previous, &updated);

    // Assert
    assert_eq!(fields, Vec::<&str>::new());
}

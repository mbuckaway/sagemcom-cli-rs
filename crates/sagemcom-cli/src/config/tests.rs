// SPDX-License-Identifier: MIT

//! Unit tests for the one-file configuration resolver.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sagemcom_config::{Config, HiddenString, OutputFormat, Protocol, template};

use super::{ConfigFlags, modem_address, resolve};

/// Set a socket parent that never exists, so validation stays independent of
/// the developer's home directory.
const SOCKET_PATH: &str = "/sagemcom-cli-test-does-not-exist/daemon.sock";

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

/// Build one valid configuration with the given host.
fn config_with_host(host: &str) -> Config {
    let mut config = Config::default();
    config.modem.host = host.to_owned();
    config.modem.user = "admin".to_owned();
    config.modem.password = HiddenString::from("fixture-input");
    config.control.socket_path = SOCKET_PATH.to_owned();
    config
}

/// Write one configuration with mode 0600 and return its path.
fn write_config(dir: &Path, name: &str, config: &Config) -> Result<PathBuf, std::io::Error> {
    let path = dir.join(name);
    std::fs::write(&path, template::render(config))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

/// Write one configuration under `<root>/sagemcom/config.toml`.
fn write_xdg_config(root: &Path, config: &Config) -> Result<PathBuf, std::io::Error> {
    let directory = root.join("sagemcom");
    std::fs::create_dir_all(&directory)?;
    write_config(&directory, template::FILE_NAME, config)
}

/// Write one configuration under `<home>/.config/sagemcom/config.toml`.
fn write_home_config(home: &Path, config: &Config) -> Result<PathBuf, std::io::Error> {
    let directory = home.join(".config").join("sagemcom");
    std::fs::create_dir_all(&directory)?;
    write_config(&directory, template::FILE_NAME, config)
}

#[test]
fn test_config_resolve_explicit_path_loads_config() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_config(dir.path(), "config.toml", &config_with_host("file-host"))?;
    let flags = ConfigFlags {
        config: Some(path.clone()),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let resolved = resolve(&flags, &env)?;

    // Assert
    assert_eq!(resolved.config.modem.host, "file-host");
    assert_eq!(resolved.path, path);
    Ok(())
}

#[test]
fn test_config_resolve_missing_file_is_configuration_error() {
    // Arrange
    let path = PathBuf::from("/sagemcom-cli-test-does-not-exist/config.toml");
    let flags = ConfigFlags {
        config: Some(path),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let result = resolve(&flags, &env);

    // Assert
    assert_eq!(
        result.as_ref().err().map(super::CliError::exit_code),
        Some(8)
    );
    assert!(matches!(result, Err(super::CliError::Config(_))));
}

#[test]
fn test_config_resolve_missing_file_message_names_the_file_and_fix() {
    // Arrange
    let path = PathBuf::from("/sagemcom-cli-test-does-not-exist/config.toml");
    let flags = ConfigFlags {
        config: Some(path),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let message = resolve(&flags, &env)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    // Assert
    assert!(message.contains("/sagemcom-cli-test-does-not-exist/config.toml"));
    assert!(message.contains("sagemcom config set modem.host"));
}

#[test]
fn test_config_resolve_directory_is_configuration_error() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let flags = ConfigFlags {
        config: Some(dir.path().to_path_buf()),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let result = resolve(&flags, &env);

    // Assert
    assert_eq!(
        result.as_ref().err().map(super::CliError::exit_code),
        Some(8)
    );
    assert!(matches!(result, Err(super::CliError::Config(_))));
    Ok(())
}

#[test]
fn test_config_resolve_loose_mode_names_chmod_fix() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_config(dir.path(), "config.toml", &config_with_host("file-host"))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    let flags = ConfigFlags {
        config: Some(path.clone()),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let message = resolve(&flags, &env)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    // Assert
    assert!(message.contains("chmod 600"));
    assert!(message.contains(&path.display().to_string()));
    Ok(())
}

#[test]
fn test_config_resolve_parse_error_names_key_and_fix() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "schema_version = 1\n")?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    let flags = ConfigFlags {
        config: Some(path),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let message = resolve(&flags, &env)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    // Assert
    assert!(message.contains("sagemcom config set modem"));
    Ok(())
}

#[test]
fn test_config_resolve_empty_password_names_stdin_fix() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let mut config = config_with_host("file-host");
    config.modem.password = HiddenString::from("");
    let path = write_config(dir.path(), "config.toml", &config)?;
    let flags = ConfigFlags {
        config: Some(path),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let message = resolve(&flags, &env)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    // Assert
    assert!(message.contains("modem.password"));
    assert!(message.contains("sagemcom config set modem.password --stdin"));
    Ok(())
}

#[test]
fn test_config_resolve_without_env_names_home() {
    // Arrange
    let flags = ConfigFlags::default();
    let env = env_with([]);

    // Act
    let message = resolve(&flags, &env)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    // Assert
    assert!(message.contains("HOME"));
}

#[test]
fn test_config_resolve_uses_xdg_before_home() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let xdg = tempfile::TempDir::new()?;
    let home = tempfile::TempDir::new()?;
    write_xdg_config(xdg.path(), &config_with_host("xdg-host"))?;
    write_home_config(home.path(), &config_with_host("home-host"))?;
    let xdg_text = xdg.path().to_string_lossy().into_owned();
    let home_text = home.path().to_string_lossy().into_owned();
    let env = env_with([
        ("XDG_CONFIG_HOME", xdg_text.as_str()),
        ("HOME", home_text.as_str()),
    ]);

    // Act
    let resolved = resolve(&ConfigFlags::default(), &env)?;

    // Assert
    assert_eq!(resolved.config.modem.host, "xdg-host");
    Ok(())
}

#[test]
fn test_config_resolve_falls_back_to_home() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let home = tempfile::TempDir::new()?;
    write_home_config(home.path(), &config_with_host("home-host"))?;
    let home_text = home.path().to_string_lossy().into_owned();
    let env = env_with([("HOME", home_text.as_str())]);

    // Act
    let resolved = resolve(&ConfigFlags::default(), &env)?;

    // Assert
    assert_eq!(resolved.config.modem.host, "home-host");
    Ok(())
}

#[test]
fn test_config_resolve_empty_xdg_falls_back_to_home() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let home = tempfile::TempDir::new()?;
    write_home_config(home.path(), &config_with_host("home-host"))?;
    let home_text = home.path().to_string_lossy().into_owned();
    let env = env_with([("XDG_CONFIG_HOME", ""), ("HOME", home_text.as_str())]);

    // Act
    let resolved = resolve(&ConfigFlags::default(), &env)?;

    // Assert
    assert_eq!(resolved.config.modem.host, "home-host");
    Ok(())
}

/// Resolve one file with a host flag set and return the modem settings.
fn resolve_with_host_flag(
    host: &str,
    config: &Config,
) -> Result<Config, Box<dyn std::error::Error>> {
    let dir = tempfile::TempDir::new()?;
    let path = write_config(dir.path(), "config.toml", config)?;
    let flags = ConfigFlags {
        config: Some(path),
        host: Some(host.to_owned()),
        ..ConfigFlags::default()
    };
    let env = env_with([]);
    Ok(resolve(&flags, &env)?.config)
}

#[test]
fn test_config_resolve_host_flag_bare_host_keeps_port() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut config = config_with_host("file-host");
    config.modem.port = 8080;

    // Act
    let resolved = resolve_with_host_flag("other-host", &config)?;

    // Assert
    assert_eq!(resolved.modem.host, "other-host");
    assert_eq!(resolved.modem.port, 8080);
    Ok(())
}

#[test]
fn test_config_resolve_host_flag_embedded_port_sets_port() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let config = config_with_host("file-host");

    // Act
    let resolved = resolve_with_host_flag("other-host:9443", &config)?;

    // Assert
    assert_eq!(resolved.modem.host, "other-host");
    assert_eq!(resolved.modem.port, 9443);
    Ok(())
}

#[test]
fn test_config_resolve_host_flag_url_keeps_scheme_and_sets_port()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let config = config_with_host("file-host");

    // Act
    let resolved = resolve_with_host_flag("https://other-host:8443", &config)?;

    // Assert
    assert_eq!(resolved.modem.host, "https://other-host:8443");
    assert_eq!(resolved.modem.port, 8443);
    Ok(())
}

#[test]
fn test_config_resolve_host_flag_url_without_port_keeps_config_port()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut config = config_with_host("file-host");
    config.modem.port = 8080;

    // Act
    let resolved = resolve_with_host_flag("https://other-host", &config)?;

    // Assert
    assert_eq!(resolved.modem.host, "https://other-host");
    assert_eq!(resolved.modem.port, 8080);
    Ok(())
}

#[test]
fn test_config_resolve_host_flag_rejects_unknown_scheme() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_config(dir.path(), "config.toml", &config_with_host("file-host"))?;
    let flags = ConfigFlags {
        config: Some(path),
        host: Some("ftp://other-host".to_owned()),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let result = resolve(&flags, &env);

    // Assert
    assert_eq!(
        result.as_ref().err().map(super::CliError::exit_code),
        Some(2)
    );
    assert!(matches!(result, Err(super::CliError::Usage(_))));
    Ok(())
}

#[test]
fn test_config_resolve_host_flag_rejects_bad_port() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_config(dir.path(), "config.toml", &config_with_host("file-host"))?;
    let flags = ConfigFlags {
        config: Some(path),
        host: Some("other-host:not-a-port".to_owned()),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let result = resolve(&flags, &env);

    // Assert
    assert_eq!(
        result.as_ref().err().map(super::CliError::exit_code),
        Some(2)
    );
    assert!(matches!(result, Err(super::CliError::Usage(_))));
    Ok(())
}

#[test]
fn test_config_resolve_user_and_password_flags_override() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_config(dir.path(), "config.toml", &config_with_host("file-host"))?;
    let flags = ConfigFlags {
        config: Some(path),
        user: Some("other-user".to_owned()),
        password: Some("other-password".to_owned()),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let resolved = resolve(&flags, &env)?;

    // Assert
    assert_eq!(resolved.config.modem.user, "other-user");
    assert_eq!(resolved.config.modem.password.expose(), "other-password");
    Ok(())
}

#[test]
fn test_config_resolve_never_writes_the_file() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_config(dir.path(), "config.toml", &config_with_host("file-host"))?;
    let before = std::fs::read(&path)?;
    let flags = ConfigFlags {
        config: Some(path.clone()),
        host: Some("other-host".to_owned()),
        user: Some("other-user".to_owned()),
        password: Some("other-password".to_owned()),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let _resolved = resolve(&flags, &env)?;
    let after = std::fs::read(&path)?;

    // Assert
    assert_eq!(after, before);
    Ok(())
}

#[test]
fn test_config_resolve_output_flag_is_not_written_to_config()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let mut config = config_with_host("file-host");
    config.output.format = OutputFormat::Jsonl;
    let path = write_config(dir.path(), "config.toml", &config)?;
    let flags = ConfigFlags {
        config: Some(path),
        output: Some(super::Format::Tsv),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let resolved = resolve(&flags, &env)?;

    // Assert
    assert_eq!(resolved.config.output.format, OutputFormat::Jsonl);
    Ok(())
}

#[test]
fn test_config_protocol_round_trips_through_the_file() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let mut config = config_with_host("file-host");
    config.modem.protocol = Protocol::Rest;
    let path = write_config(dir.path(), "config.toml", &config)?;
    let flags = ConfigFlags {
        config: Some(path),
        ..ConfigFlags::default()
    };
    let env = env_with([]);

    // Act
    let resolved = resolve(&flags, &env)?;

    // Assert
    assert_eq!(resolved.config.modem.protocol, Protocol::Rest);
    Ok(())
}

#[test]
fn test_config_modem_address_bare_host_adds_port() {
    // Act
    let address = modem_address("192.0.2.1", 80);

    // Assert
    assert_eq!(address, "192.0.2.1:80");
}

#[test]
fn test_config_modem_address_bare_ipv6_adds_brackets() {
    // Act
    let address = modem_address("2001:db8::1", 8080);

    // Assert
    assert_eq!(address, "[2001:db8::1]:8080");
}

#[test]
fn test_config_modem_address_bracketed_ipv6_keeps_brackets() {
    // Act
    let address = modem_address("[2001:db8::1]", 8080);

    // Assert
    assert_eq!(address, "[2001:db8::1]:8080");
}

#[test]
fn test_config_modem_address_host_with_port_is_unchanged() {
    // Act
    let address = modem_address("192.0.2.1:8080", 80);

    // Assert
    assert_eq!(address, "192.0.2.1:8080");
}

#[test]
fn test_config_modem_address_url_gains_port() {
    // Act
    let address = modem_address("http://192.0.2.1/cgi", 8080);

    // Assert
    assert_eq!(address, "http://192.0.2.1:8080/cgi");
}

#[test]
fn test_config_modem_address_url_with_port_is_unchanged() {
    // Act
    let address = modem_address("https://192.0.2.1:8443", 80);

    // Assert
    assert_eq!(address, "https://192.0.2.1:8443");
}

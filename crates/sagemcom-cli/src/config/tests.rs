// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};

use super::{ConfigFlags, DEFAULT_HOST, DEFAULT_USER, LayeredSources, process_env, resolve};
use crate::cli::CliError;

/// Return no environment value.
fn no_env(_key: &str) -> Option<String> {
    None
}

fn write_temp_file(name: &str, contents: &str) -> Result<PathBuf, std::io::Error> {
    let path =
        std::env::temp_dir().join(format!("sagemcom-cli-config-{}-{name}", std::process::id()));
    std::fs::write(&path, contents)?;
    Ok(path)
}

fn remove_temp_file(path: &Path) -> Result<(), std::io::Error> {
    std::fs::remove_file(path)
}

#[test]
fn test_config_defaults_are_the_oracle_values() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let sources = LayeredSources::new(&no_env, None, None);

    // Act
    let resolved = resolve(ConfigFlags::default(), sources)?;

    // Assert
    assert_eq!(resolved.config.host, DEFAULT_HOST);
    assert_eq!(resolved.config.user, DEFAULT_USER);
    assert_eq!(resolved.password, None);
    Ok(())
}

#[test]
fn test_config_flags_host_beats_environment() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let env = |key: &str| (key == "SAGEMCOM_HOST").then(|| "env-host".to_owned());
    let flags = ConfigFlags {
        host: Some("flag-host".to_owned()),
        ..ConfigFlags::default()
    };
    let sources = LayeredSources::new(&env, None, None);

    // Act
    let resolved = resolve(flags, sources)?;

    // Assert
    assert_eq!(resolved.config.host, "flag-host");
    Ok(())
}

#[test]
fn test_config_flags_user_beats_environment() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let env = |key: &str| (key == "SAGEMCOM_USER").then(|| "env-user".to_owned());
    let flags = ConfigFlags {
        user: Some("flag-user".to_owned()),
        ..ConfigFlags::default()
    };
    let sources = LayeredSources::new(&env, None, None);

    // Act
    let resolved = resolve(flags, sources)?;

    // Assert
    assert_eq!(resolved.config.user, "flag-user");
    Ok(())
}

#[test]
fn test_config_flags_password_beats_environment() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let env = |key: &str| (key == "SAGEMCOM_PASSWORD").then(|| "env-password".to_owned());
    let flags = ConfigFlags {
        password: Some("flag-password".to_owned()),
        ..ConfigFlags::default()
    };
    let sources = LayeredSources::new(&env, None, None);

    // Act
    let resolved = resolve(flags, sources)?;

    // Assert
    assert_eq!(resolved.password.as_deref(), Some("flag-password"));
    Ok(())
}

#[test]
fn test_config_environment_host_beats_env_file() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_temp_file("env-host.env", "SAGEMCOM_HOST=file-host\n")?;
    let env = |key: &str| (key == "SAGEMCOM_HOST").then(|| "env-host".to_owned());
    let sources = LayeredSources::new(&env, Some(path.as_path()), None);

    // Act
    let result = resolve(ConfigFlags::default(), sources);
    remove_temp_file(&path)?;
    let resolved = result?;

    // Assert
    assert_eq!(resolved.config.host, "env-host");
    Ok(())
}

#[test]
fn test_config_environment_user_beats_env_file() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_temp_file("env-user.env", "SAGEMCOM_USER=file-user\n")?;
    let env = |key: &str| (key == "SAGEMCOM_USER").then(|| "env-user".to_owned());
    let sources = LayeredSources::new(&env, Some(path.as_path()), None);

    // Act
    let result = resolve(ConfigFlags::default(), sources);
    remove_temp_file(&path)?;
    let resolved = result?;

    // Assert
    assert_eq!(resolved.config.user, "env-user");
    Ok(())
}

#[test]
fn test_config_environment_password_beats_env_file() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_temp_file("env-password.env", "SAGEMCOM_PASSWORD=file-password\n")?;
    let env = |key: &str| (key == "SAGEMCOM_PASSWORD").then(|| "env-password".to_owned());
    let sources = LayeredSources::new(&env, Some(path.as_path()), None);

    // Act
    let result = resolve(ConfigFlags::default(), sources);
    remove_temp_file(&path)?;
    let resolved = result?;

    // Assert
    assert_eq!(resolved.password.as_deref(), Some("env-password"));
    Ok(())
}

#[test]
fn test_config_env_file_fills_missing_environment() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_temp_file(
        "fill.env",
        "SAGEMCOM_HOST=file-host\nSAGEMCOM_USER=file-user\n",
    )?;
    let sources = LayeredSources::new(&no_env, Some(path.as_path()), None);

    // Act
    let result = resolve(ConfigFlags::default(), sources);
    remove_temp_file(&path)?;
    let resolved = result?;

    // Assert
    assert_eq!(resolved.config.host, "file-host");
    assert_eq!(resolved.config.user, "file-user");
    Ok(())
}

#[test]
fn test_config_sagemcom_key_beats_legacy_saltrouter_key() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let env = |key: &str| match key {
        "SAGEMCOM_HOST" => Some("new-host".to_owned()),
        "SALTROUTER_HOST" => Some("legacy-host".to_owned()),
        _ => None,
    };
    let sources = LayeredSources::new(&env, None, None);

    // Act
    let resolved = resolve(ConfigFlags::default(), sources)?;

    // Assert
    assert_eq!(resolved.config.host, "new-host");
    Ok(())
}

#[test]
fn test_config_saltrouter_host_is_a_fallback() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let env = |key: &str| (key == "SALTROUTER_HOST").then(|| "legacy-host".to_owned());
    let sources = LayeredSources::new(&env, None, None);

    // Act
    let resolved = resolve(ConfigFlags::default(), sources)?;

    // Assert
    assert_eq!(resolved.config.host, "legacy-host");
    Ok(())
}

#[test]
fn test_config_saltrouter_user_is_a_fallback() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let env = |key: &str| (key == "SALTROUTER_USER").then(|| "legacy-user".to_owned());
    let sources = LayeredSources::new(&env, None, None);

    // Act
    let resolved = resolve(ConfigFlags::default(), sources)?;

    // Assert
    assert_eq!(resolved.config.user, "legacy-user");
    Ok(())
}

#[test]
fn test_config_password_prefers_sagemcom_password() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let env = |key: &str| match key {
        "SAGEMCOM_PASSWORD" => Some("primary".to_owned()),
        "SAGEMCOM_PW" => Some("short".to_owned()),
        "SALTROUTER_PASSWORD" => Some("legacy".to_owned()),
        "SALTROUTER_PW" => Some("legacy-short".to_owned()),
        _ => None,
    };
    let sources = LayeredSources::new(&env, None, None);

    // Act
    let resolved = resolve(ConfigFlags::default(), sources)?;

    // Assert
    assert_eq!(resolved.password.as_deref(), Some("primary"));
    Ok(())
}

#[test]
fn test_config_password_falls_back_to_sagemcom_pw() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let env = |key: &str| match key {
        "SAGEMCOM_PW" => Some("short".to_owned()),
        "SALTROUTER_PASSWORD" => Some("legacy".to_owned()),
        _ => None,
    };
    let sources = LayeredSources::new(&env, None, None);

    // Act
    let resolved = resolve(ConfigFlags::default(), sources)?;

    // Assert
    assert_eq!(resolved.password.as_deref(), Some("short"));
    Ok(())
}

#[test]
fn test_config_password_falls_back_to_saltrouter_password() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let env = |key: &str| match key {
        "SALTROUTER_PASSWORD" => Some("legacy".to_owned()),
        "SALTROUTER_PW" => Some("legacy-short".to_owned()),
        _ => None,
    };
    let sources = LayeredSources::new(&env, None, None);

    // Act
    let resolved = resolve(ConfigFlags::default(), sources)?;

    // Assert
    assert_eq!(resolved.password.as_deref(), Some("legacy"));
    Ok(())
}

#[test]
fn test_config_password_falls_back_to_saltrouter_pw() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let env = |key: &str| (key == "SALTROUTER_PW").then(|| "legacy-short".to_owned());
    let sources = LayeredSources::new(&env, None, None);

    // Act
    let resolved = resolve(ConfigFlags::default(), sources)?;

    // Assert
    assert_eq!(resolved.password.as_deref(), Some("legacy-short"));
    Ok(())
}

#[test]
fn test_config_environment_beats_cli_toml() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_temp_file(
        "env-vs-toml.toml",
        "[modem]\nhost = \"toml-host\"\nuser = \"toml-user\"\n",
    )?;
    let env = |key: &str| (key == "SAGEMCOM_HOST").then(|| "env-host".to_owned());
    let sources = LayeredSources::new(&env, None, Some(path.as_path()));

    // Act
    let result = resolve(ConfigFlags::default(), sources);
    remove_temp_file(&path)?;
    let resolved = result?;

    // Assert
    assert_eq!(resolved.config.host, "env-host");
    assert_eq!(resolved.config.user, "toml-user");
    Ok(())
}

#[test]
fn test_config_env_file_beats_cli_toml() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let toml = write_temp_file(
        "file-vs-toml.toml",
        "[modem]\nhost = \"toml-host\"\nuser = \"toml-user\"\n",
    )?;
    let env_file = write_temp_file("file-vs-toml.env", "SAGEMCOM_USER=file-user\n")?;
    let sources = LayeredSources::new(&no_env, Some(env_file.as_path()), Some(toml.as_path()));

    // Act
    let result = resolve(ConfigFlags::default(), sources);
    remove_temp_file(&toml)?;
    remove_temp_file(&env_file)?;
    let resolved = result?;

    // Assert
    assert_eq!(resolved.config.user, "file-user");
    assert_eq!(resolved.config.host, "toml-host");
    Ok(())
}

#[test]
fn test_config_cli_toml_host_and_user_are_used() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_temp_file(
        "toml-only.toml",
        "[modem]\nhost = \"toml-host\"\nuser = \"toml-user\"\n",
    )?;
    let sources = LayeredSources::new(&no_env, None, Some(path.as_path()));

    // Act
    let result = resolve(ConfigFlags::default(), sources);
    remove_temp_file(&path)?;
    let resolved = result?;

    // Assert
    assert_eq!(resolved.config.host, "toml-host");
    assert_eq!(resolved.config.user, "toml-user");
    Ok(())
}

#[test]
fn test_config_missing_cli_toml_is_not_an_error() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let flags = ConfigFlags {
        host: Some("flag-host".to_owned()),
        user: Some("flag-user".to_owned()),
        password: Some("flag-password".to_owned()),
    };
    let sources = LayeredSources::new(&no_env, None, None);

    // Act
    let resolved = resolve(flags, sources)?;

    // Assert
    assert_eq!(resolved.config.host, "flag-host");
    assert_eq!(resolved.config.user, "flag-user");
    Ok(())
}

#[test]
fn test_config_missing_explicit_cli_toml_is_an_absent_layer()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = PathBuf::from("/nonexistent/sagemcom-cli/cli.toml");
    let flags = ConfigFlags {
        host: Some("flag-host".to_owned()),
        user: Some("flag-user".to_owned()),
        ..ConfigFlags::default()
    };
    let sources = LayeredSources::new(&no_env, None, Some(path.as_path()));

    // Act
    let resolved = resolve(flags, sources)?;

    // Assert
    assert_eq!(resolved.config.host, "flag-host");
    assert_eq!(resolved.config.user, "flag-user");
    Ok(())
}

#[test]
fn test_config_unreadable_cli_toml_is_usage_error() {
    // Arrange: a directory is not a readable TOML file.
    let path = std::env::temp_dir();
    let sources = LayeredSources::new(&no_env, None, Some(path.as_path()));

    // Act
    let result = resolve(ConfigFlags::default(), sources);

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
}

#[test]
fn test_config_invalid_cli_toml_is_usage_error() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_temp_file("invalid.toml", "modem = [\n")?;
    let sources = LayeredSources::new(&no_env, None, Some(path.as_path()));

    // Act
    let result = resolve(ConfigFlags::default(), sources);
    remove_temp_file(&path)?;

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
    Ok(())
}

#[test]
fn test_config_missing_env_file_is_not_an_error() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = PathBuf::from("/nonexistent/sagemcom-cli/creds.env");
    let sources = LayeredSources::new(&no_env, Some(path.as_path()), None);

    // Act
    let resolved = resolve(ConfigFlags::default(), sources)?;

    // Assert
    assert_eq!(resolved.config.host, DEFAULT_HOST);
    assert_eq!(resolved.password, None);
    Ok(())
}

#[test]
fn test_config_flags_debug_redacts_password() {
    // Arrange
    let flags = ConfigFlags {
        password: Some("fixture-input".to_owned()),
        ..ConfigFlags::default()
    };

    // Act
    let debug = format!("{flags:?}");

    // Assert
    assert!(!debug.contains("fixture-input"));
    assert!(debug.contains("password: \"***\""));
}

#[test]
fn test_config_flags_debug_prints_none_password() {
    // Arrange
    let flags = ConfigFlags::default();

    // Act
    let debug = format!("{flags:?}");

    // Assert
    assert!(debug.contains("password: None"));
}

#[test]
fn test_config_resolved_debug_redacts_password() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let env = |key: &str| (key == "SAGEMCOM_PASSWORD").then(|| "fixture-input".to_owned());
    let sources = LayeredSources::new(&env, None, None);

    // Act
    let resolved = resolve(ConfigFlags::default(), sources)?;
    let debug = format!("{resolved:?}");

    // Assert
    assert!(!debug.contains("fixture-input"));
    assert!(debug.contains("redacted"));
    Ok(())
}

#[test]
fn test_config_layered_sources_debug_names_the_type() {
    // Arrange
    let sources = LayeredSources::new(&no_env, None, None);

    // Act
    let debug = format!("{sources:?}");

    // Assert
    assert!(debug.contains("LayeredSources"));
}

#[test]
fn test_config_process_env_returns_none_for_unset_key() {
    // Act
    let value = process_env("SAGEMCOM_CLI_TEST_UNSET_KEY");

    // Assert
    assert_eq!(value, None);
}

#[test]
fn test_config_process_env_returns_set_value() {
    // Act
    let value = process_env("PATH");

    // Assert
    assert!(matches!(value, Some(text) if !text.is_empty()));
}

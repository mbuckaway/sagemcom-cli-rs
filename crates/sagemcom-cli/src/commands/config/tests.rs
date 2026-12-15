// SPDX-License-Identifier: MIT

//! Unit tests for the `sagemcom config` command group.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use clap::Parser;
use sagemcom_config::keys;
use sagemcom_config::{ColorName, Config, HiddenString, save, template};
use serde_json::{Value, json};

use crate::cli::{
    Cli, CliError, ColorChoice, Command, ConfigCommand, DaemonCommand, Format, GlobalArgs,
    RunOutput,
};
use crate::output::human::Palette;

use super::{
    InitInputs, MigrateRequest, SetRequest, SetValue, group_options, reload_message, run_doctor,
    run_get, run_init, run_list, run_migrate, run_path, set_value, trim_one_newline,
};

/// Set the fixed grant timestamp that the marker test writes.
const GRANT_STAMP: &str = "1770000000";
/// Set the fixture app bundle that the doctor resolves.
const FIXTURE_BUNDLE: &str = "/opt/sagemcom-cli-test/libexec/sagemcom/sagemcom-daemon.app";
/// Set the fixture bundle binary that the doctor resolves through the environment.
const FIXTURE_BINARY: &str =
    "/opt/sagemcom-cli-test/libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon";

/// Return an environment lookup over the given key-value pairs.
fn env_with<'a, const N: usize>(
    pairs: [(&'a str, &'a str); N],
) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| {
        pairs
            .iter()
            .find(|pair| pair.0 == name)
            .map(|pair| pair.1.to_owned())
            .or_else(|| (name == "SAGEMCOM_DAEMON_BINARY").then(|| FIXTURE_BINARY.to_owned()))
    }
}

/// Build one global argument set with an optional explicit config path.
fn global_with(config: Option<PathBuf>) -> GlobalArgs {
    GlobalArgs {
        config,
        ..GlobalArgs::default()
    }
}

/// Build one valid configuration whose socket sits beside the file.
fn sample_config(dir: &Path) -> Config {
    let mut config = Config::default();
    "192.0.2.1".clone_into(&mut config.modem.host);
    "admin".clone_into(&mut config.modem.user);
    config.modem.password = HiddenString::from("fixture-input");
    config.control.socket_path = dir.join("daemon.sock").to_string_lossy().into_owned();
    config
}

/// Write one valid configuration as `<dir>/sagemcom/config.toml` with mode 0600.
fn write_sample(dir: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = dir.join("sagemcom").join(template::FILE_NAME);
    save::write_atomic(&path, template::render(&sample_config(dir)).as_bytes())?;
    Ok(path)
}

/// Write the macOS grant record beside the socket.
fn write_grant(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    save::write_atomic(
        &dir.join("local-network-grant"),
        format!("v1 {GRANT_STAMP} ca.buckaway.sagemcom-daemon {FIXTURE_BUNDLE}\n").as_bytes(),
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

/// Return one home directory as an environment value.
fn home_env(home: &Path) -> String {
    home.to_string_lossy().into_owned()
}

#[test]
fn test_config_init_writes_a_private_file_and_the_set_commands() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = dir.path().join("nested").join(template::FILE_NAME);
    let global = global_with(Some(path.clone()));

    // Act
    let result = run_init(
        &global,
        false,
        &InitInputs {
            env: &env_with([]),
            uid: Some(501),
        },
    );

    // Assert
    let output = result.expect("init writes the file");
    assert_eq!(output.exit_code, 0);
    assert_eq!(
        std::fs::metadata(&path)
            .map(|metadata| metadata.permissions().mode() & 0o777)
            .ok(),
        Some(0o600)
    );
    assert_eq!(
        std::fs::metadata(dir.path().join("nested"))
            .map(|metadata| metadata.permissions().mode() & 0o777)
            .ok(),
        Some(0o700)
    );
    assert!(output.text.contains("sagemcom config set modem.host"));
    assert!(output.text.contains("sagemcom config set modem.user"));
    assert!(
        output
            .text
            .contains("sagemcom config set modem.password --stdin")
    );
}

#[test]
fn test_config_init_refuses_an_existing_file_without_force() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = dir.path().join(template::FILE_NAME);
    save::write_atomic(&path, b"sentinel").expect("write the fixture");
    let global = global_with(Some(path.clone()));

    // Act
    let result = run_init(
        &global,
        false,
        &InitInputs {
            env: &env_with([]),
            uid: Some(501),
        },
    );

    // Assert
    assert!(matches!(result, Err(CliError::Config(_))));
    assert!(result.is_err_and(|error| error.to_string().contains("--force")));
    assert_eq!(
        std::fs::read(&path)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok()),
        Some("sentinel".to_owned())
    );
}

#[test]
fn test_config_init_force_overwrites_an_existing_file() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = dir.path().join(template::FILE_NAME);
    save::write_atomic(&path, b"sentinel").expect("write the fixture");
    let global = global_with(Some(path.clone()));

    // Act
    let result = run_init(
        &global,
        true,
        &InitInputs {
            env: &env_with([]),
            uid: Some(501),
        },
    );

    // Assert
    assert!(result.is_ok());
    assert!(std::fs::read_to_string(&path).is_ok_and(|text| text.starts_with("schema_version")));
}

#[test]
fn test_config_init_refuses_root() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = dir.path().join(template::FILE_NAME);
    let global = global_with(Some(path.clone()));

    // Act
    let result = run_init(
        &global,
        false,
        &InitInputs {
            env: &env_with([]),
            uid: Some(0),
        },
    );

    // Assert
    assert!(matches!(result, Err(CliError::Config(_))));
    assert!(result.is_err_and(|error| {
        error.to_string().contains("root") && error.to_string().contains("account")
    }));
    assert!(!path.exists());
}

#[test]
fn test_config_path_reports_an_absent_file() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = dir.path().join(template::FILE_NAME);
    let global = global_with(Some(path.clone()));

    // Act
    let result = run_path(&global, &env_with([]));

    // Assert
    let output = result.expect("path resolves");
    assert!(output.text.contains(&path.to_string_lossy().into_owned()));
    assert!(output.text.contains("absent"));
}

#[test]
fn test_config_path_reports_a_present_file() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = global_with(Some(path.clone()));

    // Act
    let result = run_path(&global, &env_with([]));

    // Assert
    assert!(result.is_ok_and(|output| output.text.contains("present")));
}

#[test]
fn test_config_list_prints_one_key_per_line_and_redacts_the_password() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = global_with(Some(path));

    // Act
    let result = run_list(&global, &env_with([]));

    // Assert
    let output = result.expect("list reads the file");
    assert!(
        output
            .text
            .lines()
            .any(|line| line == "modem.host = 192.0.2.1")
    );
    assert!(
        output
            .text
            .lines()
            .any(|line| line == "modem.password = ***")
    );
    assert!(!output.text.contains("fixture-input"));
}

#[test]
fn test_config_list_show_secrets_reveals_the_password() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = GlobalArgs {
        config: Some(path),
        show_secrets: true,
        ..GlobalArgs::default()
    };

    // Act
    let result = run_list(&global, &env_with([]));

    // Assert
    assert!(result.is_ok_and(|output| {
        output
            .text
            .lines()
            .any(|line| line == "modem.password = fixture-input")
    }));
}

#[test]
fn test_config_list_json_holds_every_key() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = GlobalArgs {
        config: Some(path),
        output: Some(Format::Json),
        ..GlobalArgs::default()
    };
    let expected = keys::list(&sample_config(dir.path())).len();

    // Act
    let result = run_list(&global, &env_with([]));
    let parsed = result
        .ok()
        .and_then(|output| serde_json::from_str::<Value>(&output.text).ok());

    // Assert
    assert_eq!(
        parsed
            .as_ref()
            .and_then(Value::as_object)
            .map(serde_json::Map::len),
        Some(expected)
    );
    assert_eq!(
        parsed
            .as_ref()
            .and_then(|value| value.get("modem.password")),
        Some(&json!("***"))
    );
}

#[test]
fn test_config_list_missing_file_is_a_configuration_error() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let global = global_with(Some(dir.path().join(template::FILE_NAME)));

    // Act
    let result = run_list(&global, &env_with([]));

    // Assert
    assert!(matches!(result, Err(CliError::Config(_))));
}

#[test]
fn test_config_get_prints_a_scalar_value() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = global_with(Some(path));

    // Act
    let result = run_get(&global, "modem.host", &env_with([]));

    // Assert
    assert_eq!(
        result.map(|output| output.text),
        Ok("192.0.2.1\n".to_owned())
    );
}

#[test]
fn test_config_get_redacts_the_password() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = global_with(Some(path));

    // Act
    let result = run_get(&global, "modem.password", &env_with([]));

    // Assert
    assert_eq!(result.map(|output| output.text), Ok("***\n".to_owned()));
}

#[test]
fn test_config_get_show_secrets_reveals_the_password() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = GlobalArgs {
        config: Some(path),
        show_secrets: true,
        ..GlobalArgs::default()
    };

    // Act
    let result = run_get(&global, "modem.password", &env_with([]));

    // Assert
    assert_eq!(
        result.map(|output| output.text),
        Ok("fixture-input\n".to_owned())
    );
}

#[test]
fn test_config_get_json_quotes_the_value() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = GlobalArgs {
        config: Some(path),
        output: Some(Format::Json),
        ..GlobalArgs::default()
    };

    // Act
    let result = run_get(&global, "modem.host", &env_with([]));

    // Assert
    assert_eq!(
        result.map(|output| output.text),
        Ok("\"192.0.2.1\"\n".to_owned())
    );
}

#[test]
fn test_config_get_unknown_key_lists_a_near_match() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = global_with(Some(path));

    // Act
    let result = run_get(&global, "modem.hostt", &env_with([]));

    // Assert
    assert!(matches!(result, Err(CliError::Usage(_))));
    assert!(result.is_err_and(|error| error.to_string().contains("modem.host")));
}

#[test]
fn test_config_get_unknown_section_uses_the_key_error_text() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = global_with(Some(path));

    // Act
    let result = run_get(&global, "nope.host", &env_with([]));

    // Assert
    assert!(result.is_err_and(|error| {
        error
            .to_string()
            .contains("unknown configuration key `nope.host`")
    }));
}

#[tokio::test]
async fn test_config_set_round_trips_one_value() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    let global = global_with(Some(path.clone()));

    // Act
    let result = set_value(
        &global,
        &SetValue {
            key: "modem.host",
            value: "198.51.100.7".to_owned(),
        },
        &env_with([]),
    )
    .await;

    // Assert
    let output = result.expect("set succeeds");
    assert_eq!(output.warnings, Vec::<String>::new());
    assert!(output.text.contains("modem.host = 198.51.100.7"));
    let loaded = crate::config::load_config(&path)?;
    assert_eq!(loaded.modem.host, "198.51.100.7");
    Ok(())
}

#[tokio::test]
async fn test_config_set_rejects_an_invalid_value_and_leaves_the_file_identical()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    let before = std::fs::read(&path)?;
    let global = global_with(Some(path.clone()));

    // Act
    let result = set_value(
        &global,
        &SetValue {
            key: "daemon.interval_secs",
            value: "0".to_owned(),
        },
        &env_with([]),
    )
    .await;

    // Assert
    assert!(matches!(result, Err(CliError::Config(_))));
    assert!(result.is_err_and(|error| {
        error.to_string().contains("daemon.interval_secs")
            && error.to_string().contains("1..=86400")
    }));
    assert_eq!(std::fs::read(&path)?, before);
    Ok(())
}

#[tokio::test]
async fn test_config_set_missing_file_names_init() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let global = global_with(Some(dir.path().join(template::FILE_NAME)));

    // Act
    let result = set_value(
        &global,
        &SetValue {
            key: "modem.host",
            value: "192.0.2.9".to_owned(),
        },
        &env_with([]),
    )
    .await;

    // Assert
    assert!(matches!(result, Err(CliError::Config(_))));
    assert!(result.is_err_and(|error| error.to_string().contains("sagemcom config init")));
    Ok(())
}

#[tokio::test]
async fn test_config_set_unknown_key_is_a_usage_error() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    let global = global_with(Some(path));

    // Act
    let result = set_value(
        &global,
        &SetValue {
            key: "nope.host",
            value: "x".to_owned(),
        },
        &env_with([]),
    )
    .await;

    // Assert
    assert!(matches!(result, Err(CliError::Usage(_))));
    Ok(())
}

#[tokio::test]
async fn test_config_set_redacts_the_password_in_its_output()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    let global = global_with(Some(path.clone()));

    // Act
    let result = set_value(
        &global,
        &SetValue {
            key: "modem.password",
            value: "new-secret".to_owned(),
        },
        &env_with([]),
    )
    .await;

    // Assert
    let output = result.expect("password set succeeds");
    assert!(output.text.contains("modem.password = ***"));
    assert!(!output.text.contains("new-secret"));
    Ok(())
}

#[tokio::test]
async fn test_config_set_without_a_resolvable_socket_adds_no_warning()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let mut config = sample_config(dir.path());
    config.control.socket_path = String::new();
    let path = dir.path().join("sagemcom").join(template::FILE_NAME);
    save::write_atomic(&path, template::render(&config).as_bytes())?;
    let global = global_with(Some(path));

    // Act
    let result = set_value(
        &global,
        &SetValue {
            key: "modem.host",
            value: "198.51.100.8".to_owned(),
        },
        &env_with([]),
    )
    .await;

    // Assert
    assert_eq!(
        result.map(|output| output.warnings),
        Ok(Vec::<String>::new())
    );
    Ok(())
}

#[test]
fn test_config_reload_message_reports_restart_fields() {
    // Arrange
    let response = Ok(json!({"restart_required": ["modem.host"]}));

    // Act
    let message = reload_message(response);

    // Assert
    assert!(message.is_some_and(|text| text.contains("modem.host")));
}

#[test]
fn test_config_reload_message_is_quiet_for_an_empty_list() {
    // Arrange
    let response = Ok(json!({"restart_required": []}));

    // Act
    let message = reload_message(response);

    // Assert
    assert_eq!(message, None);
}

#[test]
fn test_config_reload_message_is_quiet_for_a_missing_field() {
    // Arrange
    let response = Ok(json!({"config": {}}));

    // Act
    let message = reload_message(response);

    // Assert
    assert_eq!(message, None);
}

#[test]
fn test_config_reload_message_is_quiet_for_a_non_list_field() {
    // Arrange
    let response = Ok(json!({"restart_required": "modem.host"}));

    // Act
    let message = reload_message(response);

    // Assert
    assert_eq!(message, None);
}

#[test]
fn test_config_reload_message_is_quiet_when_no_daemon_answers() {
    // Arrange
    let response = Err(crate::daemon_client::DaemonError::Transport(
        "daemon socket not found".to_owned(),
    ));

    // Act
    let message = reload_message(response);

    // Assert
    assert_eq!(message, None);
}

#[test]
fn test_config_reload_message_warns_when_the_daemon_rejects_the_file() {
    // Arrange
    let response = Err(crate::daemon_client::DaemonError::Response {
        status: 400,
        kind: crate::daemon_client::DaemonKind::Validation,
        message: "invalid configuration".to_owned(),
        field: Some("modem.host".to_owned()),
    });

    // Act
    let message = reload_message(response);

    // Assert
    assert!(message.is_some_and(|text| text.contains("invalid configuration")));
}

#[test]
fn test_config_trim_one_newline_strips_a_line_feed() {
    // Arrange
    let value = "fixture-input\n".to_owned();

    // Act
    let trimmed = trim_one_newline(&value);

    // Assert
    assert_eq!(trimmed, "fixture-input");
}

#[test]
fn test_config_trim_one_newline_strips_a_carriage_return_pair() {
    // Arrange
    let value = "fixture-input\r\n".to_owned();

    // Act
    let trimmed = trim_one_newline(&value);

    // Assert
    assert_eq!(trimmed, "fixture-input");
}

#[test]
fn test_config_trim_one_newline_keeps_a_value_without_one() {
    // Arrange
    let value = "fixture-input".to_owned();

    // Act
    let trimmed = trim_one_newline(&value);

    // Assert
    assert_eq!(trimmed, "fixture-input");
}

#[test]
fn test_config_trim_one_newline_strips_exactly_one() {
    // Arrange
    let value = "fixture-input\n\n".to_owned();

    // Act
    let trimmed = trim_one_newline(&value);

    // Assert
    assert_eq!(trimmed, "fixture-input\n");
}

#[test]
fn test_config_trim_one_newline_keeps_an_empty_value() {
    // Arrange
    let value = String::new();

    // Act
    let trimmed = trim_one_newline(&value);

    // Assert
    assert_eq!(trimmed, "");
}

#[test]
fn test_config_migrate_writes_the_file_and_reports_the_mapping()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    std::fs::write(
        dir.path().join("cli.toml"),
        "[modem]\nhost = \"192.0.2.1\"\nuser = \"admin\"\n",
    )?;
    std::fs::write(
        dir.path().join("daemon.toml"),
        format!(
            "[daemon]\ninterval_secs = 30\nlegacy_retry_count = 3\n\n[control]\nsocket_path = \"{}\"\n",
            dir.path().join("daemon.sock").display()
        ),
    )?;
    let path = dir.path().join(template::FILE_NAME);
    let env_path = dir.path().join(".env");
    std::fs::write(&env_path, "SAGEMCOM_PASSWORD=fixture-input\n")?;
    let global = global_with(Some(path.clone()));

    // Act
    let result = run_migrate(
        &global,
        &MigrateRequest {
            from: None,
            force: false,
            import_env_file: Some(&env_path),
        },
        &env_with([]),
    );

    // Assert
    let output = result.expect("migrate succeeds");
    assert_eq!(output.exit_code, 0);
    assert!(output.text.contains("carried"));
    assert!(output.text.contains("modem.host"));
    assert!(output.text.contains("dropped"));
    assert!(output.text.contains("daemon.legacy_retry_count"));
    let loaded = crate::config::load_config(&path)?;
    assert_eq!(loaded.modem.host, "192.0.2.1");
    Ok(())
}

#[test]
fn test_config_migrate_leaves_the_old_files_untouched() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let cli_path = dir.path().join("cli.toml");
    std::fs::write(&cli_path, "[modem]\nhost = \"192.0.2.1\"\n")?;
    let before = std::fs::read(&cli_path)?;
    let global = global_with(Some(dir.path().join(template::FILE_NAME)));

    // Act
    let result = run_migrate(
        &global,
        &MigrateRequest {
            from: None,
            force: false,
            import_env_file: None,
        },
        &env_with([]),
    );

    // Assert
    assert!(result.is_ok());
    assert_eq!(std::fs::read(&cli_path)?, before);
    Ok(())
}

#[test]
fn test_config_migrate_refuses_an_existing_file_without_force()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    std::fs::write(
        dir.path().join("sagemcom").join("cli.toml"),
        "[modem]\nhost = \"192.0.2.1\"\n",
    )?;
    let global = global_with(Some(path));

    // Act
    let result = run_migrate(
        &global,
        &MigrateRequest {
            from: None,
            force: false,
            import_env_file: None,
        },
        &env_with([]),
    );

    // Assert
    assert!(matches!(result, Err(CliError::Config(_))));
    assert!(result.is_err_and(|error| error.to_string().contains("--force")));
    Ok(())
}

#[test]
fn test_config_migrate_without_old_files_names_both_paths() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let global = global_with(Some(dir.path().join(template::FILE_NAME)));

    // Act
    let result = run_migrate(
        &global,
        &MigrateRequest {
            from: None,
            force: false,
            import_env_file: None,
        },
        &env_with([]),
    );

    // Assert
    assert!(result.is_err_and(|error| {
        error.to_string().contains("cli.toml") && error.to_string().contains("daemon.toml")
    }));
    Ok(())
}

#[test]
fn test_config_migrate_imports_the_password_from_an_env_file()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    std::fs::write(
        dir.path().join("daemon.toml"),
        format!(
            "[modem]\nhost = \"192.0.2.1\"\nuser = \"admin\"\n\n[control]\nsocket_path = \"{}\"\n",
            dir.path().join("daemon.sock").display()
        ),
    )?;
    let env_path = dir.path().join(".env");
    std::fs::write(&env_path, "SAGEMCOM_PASSWORD=fixture-input\n")?;
    let path = dir.path().join(template::FILE_NAME);
    let global = global_with(Some(path.clone()));

    // Act
    let result = run_migrate(
        &global,
        &MigrateRequest {
            from: None,
            force: false,
            import_env_file: Some(&env_path),
        },
        &env_with([]),
    );

    // Assert
    assert!(result.is_ok());
    let loaded = crate::config::load_config(&path)?;
    assert_eq!(loaded.modem.password.expose(), "fixture-input");
    Ok(())
}

#[test]
fn test_config_migrate_reads_the_explicit_from_directory() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let old = tempfile::TempDir::new()?;
    std::fs::write(
        old.path().join("cli.toml"),
        "[modem]\nhost = \"192.0.2.1\"\nuser = \"a\"\n",
    )?;
    std::fs::write(
        old.path().join("daemon.toml"),
        format!(
            "[modem]\nuser = \"admin\"\n\n[control]\nsocket_path = \"{}\"\n",
            old.path().join("daemon.sock").display()
        ),
    )?;
    std::fs::write(old.path().join(".env"), "SAGEMCOM_PASSWORD=fixture-input\n")?;
    let target = tempfile::TempDir::new()?;
    let path = target.path().join(template::FILE_NAME);
    let global = global_with(Some(path.clone()));

    // Act
    let result = run_migrate(
        &global,
        &MigrateRequest {
            from: Some(old.path()),
            force: false,
            import_env_file: Some(&old.path().join(".env")),
        },
        &env_with([]),
    );

    // Assert
    assert!(result.is_ok());
    let loaded = crate::config::load_config(&path)?;
    assert_eq!(loaded.modem.host, "192.0.2.1");
    Ok(())
}

#[test]
fn test_config_migrate_missing_env_file_is_a_configuration_error()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    std::fs::write(
        dir.path().join("cli.toml"),
        "[modem]\nhost = \"192.0.2.1\"\n",
    )?;
    let global = global_with(Some(dir.path().join(template::FILE_NAME)));
    let missing = dir.path().join("missing.env");

    // Act
    let result = run_migrate(
        &global,
        &MigrateRequest {
            from: None,
            force: false,
            import_env_file: Some(&missing),
        },
        &env_with([]),
    );

    // Assert
    assert!(matches!(result, Err(CliError::Config(_))));
    Ok(())
}

#[test]
fn test_config_doctor_good_config_exits_zero() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    write_grant(dir.path())?;
    write_service_files(dir.path())?;
    let home = home_env(dir.path());
    let env = env_with([("HOME", home.as_str())]);
    let global = global_with(Some(path));

    // Act
    let result = run_doctor(&global, &env, &|_socket| true);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 0, "{}", output.text);
    assert!(
        output
            .text
            .lines()
            .skip(1)
            .all(|line| line.starts_with("ok"))
    );
    Ok(())
}

#[test]
fn test_config_doctor_loose_mode_exits_eight() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    write_grant(dir.path())?;
    write_service_files(dir.path())?;
    let home = home_env(dir.path());
    let env = env_with([("HOME", home.as_str())]);
    let global = global_with(Some(path));

    // Act
    let result = run_doctor(&global, &env, &|_socket| true);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 8);
    assert!(output.text.contains("chmod 600"));
    Ok(())
}

#[test]
fn test_config_doctor_missing_file_exits_eight() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let global = global_with(Some(dir.path().join(template::FILE_NAME)));

    // Act
    let result = run_doctor(&global, &env_with([]), &|_socket| true);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 8);
    assert!(output.text.contains("sagemcom config init"));
    Ok(())
}

#[test]
fn test_config_doctor_directory_path_exits_eight() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let global = global_with(Some(dir.path().to_path_buf()));

    // Act
    let result = run_doctor(&global, &env_with([]), &|_socket| true);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 8);
    assert!(output.text.contains("not a regular file"));
    Ok(())
}

#[tokio::test]
async fn test_config_set_refuses_a_value_and_stdin_together()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    let global = global_with(Some(path));

    // Act
    let result = super::run_set(
        &global,
        SetRequest {
            key: "modem.host",
            value: Some("192.0.2.1".to_owned()),
            stdin: true,
        },
        &env_with([]),
    )
    .await;

    // Assert
    assert!(matches!(result, Err(CliError::Usage(_))));
    Ok(())
}

#[tokio::test]
async fn test_config_set_without_a_value_names_stdin() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    let global = global_with(Some(path));

    // Act
    let result = super::run_set(
        &global,
        SetRequest {
            key: "modem.password",
            value: None,
            stdin: false,
        },
        &env_with([]),
    )
    .await;

    // Assert
    assert!(result.is_err_and(|error| {
        matches!(error, CliError::Usage(_)) && error.to_string().contains("--stdin")
    }));
    Ok(())
}

#[test]
fn test_config_doctor_reachability_only_exits_five() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    write_grant(dir.path())?;
    write_service_files(dir.path())?;
    let home = home_env(dir.path());
    let env = env_with([("HOME", home.as_str())]);
    let global = global_with(Some(path));

    // Act
    let result = run_doctor(&global, &env, &|_socket| false);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 5);
    assert!(output.text.contains("daemon socket"));
    Ok(())
}

#[test]
fn test_config_doctor_missing_service_file_exits_eight() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    write_grant(dir.path())?;
    let home = home_env(dir.path());
    let env = env_with([("HOME", home.as_str())]);
    let global = global_with(Some(path));

    // Act
    let result = run_doctor(&global, &env, &|_socket| true);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 8);
    assert!(output.text.contains("sagemcom-daemon install"));
    Ok(())
}

#[test]
fn test_config_doctor_missing_required_key_exits_eight() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let mut config = sample_config(dir.path());
    config.modem.password = HiddenString::from("");
    let path = dir.path().join("sagemcom").join(template::FILE_NAME);
    save::write_atomic(&path, template::render(&config).as_bytes())?;
    write_grant(dir.path())?;
    write_service_files(dir.path())?;
    let home = home_env(dir.path());
    let env = env_with([("HOME", home.as_str())]);
    let global = global_with(Some(path));

    // Act
    let result = run_doctor(&global, &env, &|_socket| true);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 8);
    assert!(output.text.contains("modem.password"));
    Ok(())
}

#[test]
fn test_config_doctor_bad_daemon_range_exits_eight() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let mut config = sample_config(dir.path());
    config.daemon.interval_secs = 0;
    let path = dir.path().join("sagemcom").join(template::FILE_NAME);
    save::write_atomic(&path, template::render(&config).as_bytes())?;
    write_grant(dir.path())?;
    write_service_files(dir.path())?;
    let home = home_env(dir.path());
    let env = env_with([("HOME", home.as_str())]);
    let global = global_with(Some(path));

    // Act
    let result = run_doctor(&global, &env, &|_socket| true);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 8);
    assert!(output.text.contains("daemon.interval_secs"));
    Ok(())
}

#[test]
fn test_config_doctor_world_writable_socket_parent_exits_eight()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let socket_dir = dir.path().join("sock");
    std::fs::create_dir(&socket_dir)?;
    std::fs::set_permissions(&socket_dir, std::fs::Permissions::from_mode(0o777))?;
    let mut config = sample_config(dir.path());
    config.control.socket_path = socket_dir
        .join("daemon.sock")
        .to_string_lossy()
        .into_owned();
    let path = dir.path().join("sagemcom").join(template::FILE_NAME);
    save::write_atomic(&path, template::render(&config).as_bytes())?;
    write_grant(&socket_dir)?;
    write_service_files(dir.path())?;
    let home = home_env(dir.path());
    let env = env_with([("HOME", home.as_str())]);
    let global = global_with(Some(path));

    // Act
    let result = run_doctor(&global, &env, &|_socket| true);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 8);
    assert!(output.text.contains("go-w"));
    Ok(())
}

#[test]
fn test_config_doctor_loose_config_directory_exits_eight() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let config_dir = dir.path().join("conf");
    std::fs::create_dir(&config_dir)?;
    std::fs::set_permissions(&config_dir, std::fs::Permissions::from_mode(0o755))?;
    let path = config_dir.join(template::FILE_NAME);
    save::write_atomic(
        &path,
        template::render(&sample_config(dir.path())).as_bytes(),
    )?;
    write_grant(dir.path())?;
    write_service_files(dir.path())?;
    let home = home_env(dir.path());
    let env = env_with([("HOME", home.as_str())]);
    let global = global_with(Some(path));

    // Act
    let result = run_doctor(&global, &env, &|_socket| true);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 8);
    assert!(output.text.contains("config directory mode"));
    Ok(())
}

#[test]
fn test_config_group_options_fall_back_to_the_schema_default() {
    // Arrange
    let global = GlobalArgs::default();

    // Act
    let options = group_options(&global);

    // Assert
    assert_eq!(options.format, Format::Human);
    assert!(!options.show_secrets);
}

#[test]
fn test_config_group_options_keep_the_output_flag_and_show_secrets() {
    // Arrange
    let global = GlobalArgs {
        output: Some(Format::Tsv),
        show_secrets: true,
        ..GlobalArgs::default()
    };

    // Act
    let options = group_options(&global);

    // Assert
    assert_eq!(options.format, Format::Tsv);
    assert!(options.show_secrets);
}

#[test]
fn test_config_group_options_color_never_disables_color() {
    // Arrange
    let global = GlobalArgs {
        color: Some(ColorChoice::Never),
        ..GlobalArgs::default()
    };

    // Act
    let options = group_options(&global);

    // Assert
    assert!(!options.human.color);
    assert_eq!(options.human.palette, Palette::default());
}

#[test]
fn test_config_group_options_color_always_enables_color() {
    // Arrange
    let global = GlobalArgs {
        color: Some(ColorChoice::Always),
        ..GlobalArgs::default()
    };

    // Act
    let options = group_options(&global);

    // Assert
    assert!(options.human.color);
    assert_eq!(options.human.palette, Palette::default());
}

#[test]
fn test_cli_parses_config_init_force() {
    // Arrange
    let args = ["sagemcom", "config", "init", "--force"];

    // Act
    let parsed = Cli::try_parse_from(args).ok();

    // Assert
    assert!(matches!(
        parsed.map(|cli| cli.command),
        Some(Command::Config {
            command: ConfigCommand::Init { force: true }
        })
    ));
}

#[test]
fn test_cli_parses_config_set_stdin() {
    // Arrange
    let args = ["sagemcom", "config", "set", "modem.password", "--stdin"];

    // Act
    let parsed = Cli::try_parse_from(args).ok();

    // Assert
    assert!(matches!(
        parsed.map(|cli| cli.command),
        Some(Command::Config {
            command: ConfigCommand::Set {
                stdin: true,
                value: None,
                ..
            }
        })
    ));
}

#[test]
fn test_cli_rejects_a_config_set_value_with_stdin() {
    // Arrange
    let args = [
        "sagemcom",
        "config",
        "set",
        "modem.host",
        "192.0.2.1",
        "--stdin",
    ];

    // Act
    let parsed = Cli::try_parse_from(args);

    // Assert
    assert!(parsed.is_err());
}

#[test]
fn test_cli_parses_daemon_reload() {
    // Arrange
    let args = ["sagemcom", "daemon", "reload"];

    // Act
    let parsed = Cli::try_parse_from(args).ok();

    // Assert
    assert!(matches!(
        parsed.map(|cli| cli.command),
        Some(Command::Daemon {
            command: DaemonCommand::Reload
        })
    ));
}

#[test]
fn test_cli_parses_config_migrate_options() {
    // Arrange
    let args = [
        "sagemcom",
        "config",
        "migrate",
        "--from",
        "/tmp/old",
        "--force",
        "--import-env-file",
        "/tmp/old/.env",
    ];

    // Act
    let parsed = Cli::try_parse_from(args).ok();

    // Assert
    assert!(matches!(
        parsed.map(|cli| cli.command),
        Some(Command::Config {
            command: ConfigCommand::Migrate {
                force: true,
                from: Some(_),
                import_env_file: Some(_),
            }
        })
    ));
}

#[test]
fn test_config_run_output_reports_a_zero_exit_code_on_success() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = global_with(Some(path));

    // Act
    let result: Result<RunOutput, CliError> = run_get(&global, "modem.host", &env_with([]));

    // Assert
    assert_eq!(result.map(|output| output.exit_code), Ok(0));
}

#[test]
fn test_config_list_keeps_an_output_format_other_than_json() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = GlobalArgs {
        config: Some(path),
        output: Some(Format::Jsonl),
        ..GlobalArgs::default()
    };

    // Act
    let result = run_list(&global, &env_with([]));
    let parsed = result.ok().and_then(|output| {
        output
            .text
            .lines()
            .next()
            .and_then(|line| serde_json::from_str::<Value>(line).ok())
    });

    // Assert
    assert_eq!(
        parsed.as_ref().and_then(|value| value.get("modem.host")),
        Some(&json!("192.0.2.1"))
    );
}

#[test]
fn test_config_get_output_format_default_is_the_plain_value() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = write_sample(dir.path()).expect("write the fixture");
    let global = global_with(Some(path));

    // Act
    let result = run_get(&global, "daemon.interval_secs", &env_with([]));

    // Assert
    assert_eq!(result.map(|output| output.text), Ok("60\n".to_owned()));
}

#[tokio::test]
async fn test_config_run_routes_path_without_a_configuration_file()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let global = global_with(Some(dir.path().join(template::FILE_NAME)));

    // Act
    let result = super::run(&global, ConfigCommand::Path).await;

    // Assert
    assert!(result.is_ok_and(|output| output.text.contains("(absent)")));
    Ok(())
}

#[test]
fn test_config_init_write_failure_names_the_file() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a regular file blocks the directory that the write must create.
    let dir = tempfile::TempDir::new()?;
    let blocked = dir.path().join("blocked");
    std::fs::write(&blocked, "not a directory")?;
    let global = global_with(Some(blocked.join(template::FILE_NAME)));

    // Act
    let result = run_init(
        &global,
        false,
        &InitInputs {
            env: &env_with([]),
            uid: Some(501),
        },
    );

    // Assert
    assert!(matches!(result, Err(CliError::Config(_))));
    assert!(result.is_err_and(|error| error.to_string().contains("cannot write")));
    Ok(())
}

#[test]
fn test_config_doctor_invalid_toml_exits_eight() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let config_dir = dir.path().join("sagemcom");
    let path = config_dir.join(template::FILE_NAME);
    save::write_atomic(&path, b"this is not toml =")?;
    write_service_files(dir.path())?;
    let home = home_env(dir.path());
    let env = env_with([("HOME", home.as_str())]);
    let global = global_with(Some(path));

    // Act
    let result = run_doctor(&global, &env, &|_socket| true);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 8);
    assert!(output.text.contains("configuration values"));
    Ok(())
}

#[test]
fn test_config_doctor_without_home_reports_the_service_path()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let config_dir = dir.path().join("sagemcom");
    let path = config_dir.join(template::FILE_NAME);
    let config = sample_config(&config_dir);
    save::write_atomic(&path, template::render(&config).as_bytes())?;
    write_grant(&config_dir)?;
    let global = global_with(Some(path));

    // Act
    let result = run_doctor(&global, &env_with([]), &|_socket| true);

    // Assert
    let output = result.expect("doctor runs");
    assert_eq!(output.exit_code, 8);
    assert!(output.text.contains("HOME"));
    Ok(())
}

#[test]
fn test_config_doctor_grant_not_required_passes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — no marker is written, and the configuration does not ask for one.
    let dir = tempfile::TempDir::new()?;
    let config_dir = dir.path().join("sagemcom");
    let path = config_dir.join(template::FILE_NAME);
    let mut config = sample_config(&config_dir);
    config.daemon.require_local_network_grant = false;
    save::write_atomic(&path, template::render(&config).as_bytes())?;
    write_service_files(dir.path())?;
    let home = home_env(dir.path());
    let env = env_with([("HOME", home.as_str())]);
    let global = global_with(Some(path));

    // Act
    let result = run_doctor(&global, &env, &|_socket| true);

    // Assert
    assert_eq!(result.map(|output| output.exit_code), Ok(0));
    Ok(())
}

#[test]
fn test_config_list_reads_an_initialized_file() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join("sagemcom").join(template::FILE_NAME);
    let global = global_with(Some(path));
    run_init(
        &global,
        false,
        &InitInputs {
            env: &env_with([]),
            uid: Some(501),
        },
    )
    .expect("init writes the file");

    // Act
    let result = run_list(&global, &env_with([]));

    // Assert
    assert_eq!(
        result.map(|output| {
            output
                .text
                .lines()
                .find(|line| line.starts_with("modem.host"))
                .map(str::to_owned)
        }),
        Ok(Some("modem.host = ".to_owned()))
    );
    Ok(())
}

#[tokio::test]
async fn test_config_set_bootstraps_the_host_on_an_initialized_file()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join("sagemcom").join(template::FILE_NAME);
    let global = global_with(Some(path.clone()));
    run_init(
        &global,
        false,
        &InitInputs {
            env: &env_with([]),
            uid: Some(501),
        },
    )
    .expect("init writes the file");

    // Act
    let result = set_value(
        &global,
        &SetValue {
            key: "modem.host",
            value: "192.0.2.1".to_owned(),
        },
        &env_with([]),
    )
    .await;

    // Assert
    assert!(result.is_ok());
    let loaded = crate::config::read_config(&path)?;
    assert_eq!(loaded.modem.host, "192.0.2.1");
    Ok(())
}

#[tokio::test]
async fn test_config_set_completes_the_required_keys() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — only the password is still empty.
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join("sagemcom").join(template::FILE_NAME);
    let mut config = sample_config(dir.path());
    config.modem.password = HiddenString::from("");
    save::write_atomic(&path, template::render(&config).as_bytes())?;
    let global = global_with(Some(path.clone()));

    // Act
    let result = set_value(
        &global,
        &SetValue {
            key: "modem.password",
            value: "fixture-input".to_owned(),
        },
        &env_with([]),
    )
    .await;

    // Assert
    assert!(result.is_ok());
    let loaded = crate::config::load_config(&path)?;
    assert_eq!(loaded.modem.password.expose(), "fixture-input");
    Ok(())
}

#[test]
fn test_config_list_color_always_styles_keys_with_configured_color()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join("sagemcom").join(template::FILE_NAME);
    let mut config = sample_config(dir.path());
    config.output.colors.key = ColorName::Red;
    save::write_atomic(&path, template::render(&config).as_bytes())?;
    let global = GlobalArgs {
        config: Some(path),
        color: Some(ColorChoice::Always),
        ..GlobalArgs::default()
    };

    // Act
    let output = run_list(&global, &env_with([]))?;

    // Assert
    assert!(
        output
            .text
            .contains("\x1b[31mmodem.host\x1b[0m = 192.0.2.1")
    );
    Ok(())
}

#[test]
fn test_config_list_human_route_keeps_plain_text_without_ansi()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join("sagemcom").join(template::FILE_NAME);
    let config = sample_config(dir.path());
    save::write_atomic(&path, template::render(&config).as_bytes())?;
    let global = GlobalArgs {
        config: Some(path),
        output: Some(Format::Human),
        ..GlobalArgs::default()
    };

    // Act
    let output = run_list(&global, &env_with([]))?;

    // Assert
    assert!(output.text.contains("modem.host = 192.0.2.1"));
    assert!(!output.text.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_config_get_color_always_styles_number_value() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    let global = GlobalArgs {
        config: Some(path),
        color: Some(ColorChoice::Always),
        ..GlobalArgs::default()
    };

    // Act
    let output = run_get(&global, "daemon.interval_secs", &env_with([]))?;

    // Assert
    assert_eq!(output.text, "\x1b[93m60\x1b[0m\n");
    Ok(())
}

#[test]
fn test_config_get_human_route_keeps_plain_scalar() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_sample(dir.path())?;
    let global = GlobalArgs {
        config: Some(path),
        output: Some(Format::Human),
        ..GlobalArgs::default()
    };

    // Act
    let output = run_get(&global, "daemon.interval_secs", &env_with([]))?;

    // Assert
    assert_eq!(output.text, "60\n");
    Ok(())
}

#[test]
fn test_config_doctor_color_always_styles_fail_line() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = dir.path().join(template::FILE_NAME);
    let global = GlobalArgs {
        config: Some(path),
        color: Some(ColorChoice::Always),
        ..GlobalArgs::default()
    };

    // Act
    let output = run_doctor(&global, &env_with([]), &|_socket| true).expect("doctor runs");

    // Assert
    assert!(output.text.contains("\x1b[96mconfig doctor:"));
    assert!(output.text.contains("\x1b[91mFAIL config file"));
    assert_eq!(output.exit_code, 8);
}

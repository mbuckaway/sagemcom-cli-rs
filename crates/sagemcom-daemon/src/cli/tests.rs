// SPDX-License-Identifier: MIT

use std::error::Error;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use clap::{CommandFactory, Parser};
use tempfile::TempDir;

use super::{Cli, Command, ExitStatus, RunContext, run};

/// Return no environment value.
fn no_env(_key: &str) -> Option<String> {
    None
}

/// Build the startup arguments for one configuration file.
fn startup_cli(config: &Path) -> Cli {
    Cli::try_parse_from([
        "sagemcom-daemon",
        "--config",
        config.to_str().expect("the temporary path is UTF-8"),
    ])
    .expect("the startup arguments parse")
}

/// Build the `init` arguments for one configuration file.
fn init_cli(config: &Path, force: bool) -> Cli {
    let mut arguments = vec![
        "sagemcom-daemon".to_owned(),
        "init".to_owned(),
        "--config".to_owned(),
        config
            .to_str()
            .expect("the temporary path is UTF-8")
            .to_owned(),
    ];
    if force {
        arguments.push("--force".to_owned());
    }
    Cli::try_parse_from(arguments).expect("the init arguments parse")
}

/// Write one `daemon.toml` and return its path.
fn write_config(dir: &Path, body: &str) -> Result<PathBuf, io::Error> {
    let path = dir.join("daemon.toml");
    fs::write(&path, body)?;
    Ok(path)
}

/// Build a configuration body that passes validation for one private dir.
fn valid_body(dir: &Path) -> String {
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
        .expect("make the temporary directory private");
    format!(
        "[modem]\nhost = \"192.168.1.1\"\n[control]\nsocket_path = \"{}\"\n",
        dir.join("daemon.sock").display()
    )
}

/// Run one CLI with an explicit environment and capture both streams.
fn run_with(
    cli: &Cli,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<(ExitStatus, String, String), Box<dyn Error>> {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let status = {
        let mut context = RunContext {
            env,
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        run(cli, &mut context)?
    };
    Ok((
        status,
        String::from_utf8(stdout)?,
        String::from_utf8(stderr)?,
    ))
}

#[test]
fn test_cli_command_definition_is_sound() {
    // Act
    Cli::command().debug_assert();
}

#[test]
fn test_cli_rejects_unknown_flag() {
    // Act
    let error =
        Cli::try_parse_from(["sagemcom-daemon", "--nope"]).expect_err("the flag is unknown");

    // Assert
    assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument);
}

#[test]
fn test_cli_parses_init_with_config_and_force() -> Result<(), Box<dyn Error>> {
    // Act
    let cli = Cli::try_parse_from([
        "sagemcom-daemon",
        "init",
        "--config",
        "/tmp/daemon.toml",
        "--force",
    ])?;

    // Assert
    assert_eq!(cli.config, Some(PathBuf::from("/tmp/daemon.toml")));
    assert!(matches!(cli.command, Some(Command::Init { force: true })));
    Ok(())
}

#[test]
fn test_cli_exit_status_codes() {
    // Act
    let codes = (
        ExitStatus::Success.code(),
        ExitStatus::Failure.code(),
        ExitStatus::Usage.code(),
        ExitStatus::Authentication.code(),
    );

    // Assert
    assert_eq!(codes, (0, 1, 2, 3));
}

#[test]
fn test_cli_init_writes_template_and_exits_zero() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");

    // Act
    let (status, stdout, _) = run_with(&init_cli(&path, false), &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert!(path.is_file());
    assert!(stdout.contains("wrote"));
    Ok(())
}

#[test]
fn test_cli_init_refuses_existing_and_exits_one() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "original\n")?;

    // Act
    let (status, _, stderr) = run_with(&init_cli(&path, false), &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Failure);
    assert!(stderr.contains("--force"));
    Ok(())
}

#[test]
fn test_cli_init_unresolvable_config_path_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let cli = Cli::try_parse_from(["sagemcom-daemon", "init"])?;

    // Act
    let (status, _, stderr) = run_with(&cli, &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Usage);
    assert!(stderr.contains("--config"));
    Ok(())
}

#[test]
fn test_cli_init_force_overwrites() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("daemon.toml");
    fs::write(&path, "original\n")?;

    // Act
    let (status, _, _) = run_with(&init_cli(&path, true), &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert!(fs::read_to_string(&path)?.starts_with('#'));
    Ok(())
}

#[test]
fn test_cli_startup_unresolvable_config_path_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let cli = Cli::try_parse_from(["sagemcom-daemon"])?;

    // Act
    let (status, _, stderr) = run_with(&cli, &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Usage);
    assert!(stderr.contains("--config"));
    Ok(())
}

#[test]
fn test_cli_startup_invalid_port_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), "[modem]\nhost = \"192.168.1.1\"\nport = 0\n")?;

    // Act
    let (status, _, stderr) = run_with(&startup_cli(&path), &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Usage);
    assert!(stderr.contains("modem.port"));
    Ok(())
}

#[test]
fn test_cli_startup_missing_config_file_warns_and_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = dir.path().join("absent.toml");

    // Act
    let (status, _, stderr) = run_with(&startup_cli(&path), &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Usage);
    assert!(stderr.contains("not found"));
    assert!(stderr.contains("sagemcom-daemon init"));
    Ok(())
}

#[test]
fn test_cli_startup_unreadable_config_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;

    // Act
    let (status, _, stderr) = run_with(&startup_cli(dir.path()), &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Usage);
    assert!(stderr.contains("cannot read"));
    Ok(())
}

#[test]
fn test_cli_startup_unknown_key_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), "[daemon]\nbogus = 1\n")?;

    // Act
    let (status, _, stderr) = run_with(&startup_cli(&path), &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Usage);
    assert!(stderr.contains("cannot parse"));
    Ok(())
}

#[test]
fn test_cli_startup_missing_secret_exits_three() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_body(dir.path()))?;

    // Act
    let (status, _, stderr) = run_with(&startup_cli(&path), &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Authentication);
    assert!(stderr.contains("no password"));
    Ok(())
}

#[test]
fn test_cli_startup_valid_config_exits_zero() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_body(dir.path()))?;
    let env = |name: &str| match name {
        "SAGEMCOM_PASSWORD" => Some("hunter2".to_owned()),
        _ => None,
    };

    // Act
    let (status, stdout, stderr) = run_with(&startup_cli(&path), &env)?;

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert!(!stdout.contains("hunter2"));
    assert!(!stderr.contains("hunter2"));
    Ok(())
}

#[test]
fn test_cli_startup_reads_env_file() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_body(dir.path()))?;
    let env_file = dir.path().join(".env");
    fs::write(&env_file, "SAGEMCOM_PASSWORD=from-file\n")?;
    fs::set_permissions(&env_file, fs::Permissions::from_mode(0o600))?;
    let cli = Cli::try_parse_from([
        "sagemcom-daemon",
        "--config",
        path.to_str().expect("the temporary path is UTF-8"),
        "--env-file",
        env_file.to_str().expect("the temporary path is UTF-8"),
    ])?;

    // Act
    let (status, _, _) = run_with(&cli, &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Success);
    Ok(())
}

#[test]
fn test_cli_startup_loose_env_file_exits_three() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_body(dir.path()))?;
    let env_file = dir.path().join(".env");
    fs::write(&env_file, "SAGEMCOM_PASSWORD=from-file\n")?;
    fs::set_permissions(&env_file, fs::Permissions::from_mode(0o644))?;
    let cli = Cli::try_parse_from([
        "sagemcom-daemon",
        "--config",
        path.to_str().expect("the temporary path is UTF-8"),
        "--env-file",
        env_file.to_str().expect("the temporary path is UTF-8"),
    ])?;

    // Act
    let (status, _, stderr) = run_with(&cli, &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Authentication, "stderr: {stderr}");
    assert!(stderr.contains("chmod 600"), "stderr: {stderr}");
    Ok(())
}

#[test]
fn test_cli_startup_missing_explicit_env_file_exits_three() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let path = write_config(dir.path(), &valid_body(dir.path()))?;
    let env_file = dir.path().join("absent.env");
    let cli = Cli::try_parse_from([
        "sagemcom-daemon",
        "--config",
        path.to_str().expect("the temporary path is UTF-8"),
        "--env-file",
        env_file.to_str().expect("the temporary path is UTF-8"),
    ])?;

    // Act
    let (status, _, stderr) = run_with(&cli, &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Authentication, "stderr: {stderr}");
    assert!(stderr.contains("cannot read the env file"));
    Ok(())
}

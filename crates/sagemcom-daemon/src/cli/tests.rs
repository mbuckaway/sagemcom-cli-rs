// SPDX-License-Identifier: MIT

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use clap::{CommandFactory, Parser};
use tempfile::TempDir;

use super::{Cli, Command, ExitStatus, RunContext, process_command, remove_password_env, run};

/// Return no environment value.
fn no_env(_key: &str) -> Option<String> {
    None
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
fn test_cli_parses_start() -> Result<(), Box<dyn Error>> {
    // Act
    let cli = Cli::try_parse_from(["sagemcom-daemon", "start"])?;

    // Assert
    assert!(matches!(cli.command, Some(Command::Start)));
    Ok(())
}

#[test]
fn test_cli_parses_a_log_file() -> Result<(), Box<dyn Error>> {
    // Act
    let cli = Cli::try_parse_from(["sagemcom-daemon", "--log-file", "/tmp/daemon.log"])?;

    // Assert
    assert_eq!(cli.log_file, Some(PathBuf::from("/tmp/daemon.log")));
    Ok(())
}

#[test]
fn test_cli_log_file_defaults_to_none() -> Result<(), Box<dyn Error>> {
    // Act
    let cli = Cli::try_parse_from(["sagemcom-daemon"])?;

    // Assert
    assert_eq!(cli.log_file, None);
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
        ExitStatus::Network.code(),
    );

    // Assert
    assert_eq!(codes, (0, 1, 2, 3, 5));
}

#[test]
fn test_cli_run_without_subcommand_returns_failure() -> Result<(), Box<dyn Error>> {
    // Arrange
    let cli = Cli::try_parse_from(["sagemcom-daemon"])?;

    // Act
    let (status, _, stderr) = run_with(&cli, &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Failure);
    assert!(stderr.contains("async daemon entry"), "stderr: {stderr}");
    Ok(())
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
fn test_cli_process_command_rejects_an_empty_command() {
    // Act
    let result = process_command(&[]).map_err(|error| error.kind());

    // Assert
    assert_eq!(result, Err(std::io::ErrorKind::InvalidInput));
}

#[test]
fn test_cli_process_command_accepts_a_zero_status() {
    // Act
    let result = process_command(&["/usr/bin/true"]).map_err(|error| error.kind());

    // Assert
    assert_eq!(result, Ok(()));
}

#[test]
fn test_cli_process_command_rejects_a_nonzero_status() {
    // Act
    let result = process_command(&["/usr/bin/false"]).map_err(|error| error.kind());

    // Assert
    assert_eq!(result, Err(std::io::ErrorKind::Other));
}

#[test]
fn test_cli_remove_password_env_keeps_the_secret_from_the_child() {
    // Arrange — a command that would otherwise inherit the password.
    let mut command = std::process::Command::new("/usr/bin/env");
    command
        .env("SAGEMCOM_PASSWORD", "hunter2")
        .env("SAGEMCOM_PW", "hunter2");

    // Act
    remove_password_env(&mut command);
    let output = command.output().expect("env runs");

    // Assert
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(!text.contains("SAGEMCOM_PASSWORD="), "env: {text}");
    assert!(!text.contains("SAGEMCOM_PW="), "env: {text}");
}

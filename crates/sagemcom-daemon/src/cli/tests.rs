// SPDX-License-Identifier: MIT

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use clap::{CommandFactory, Parser};
use tempfile::TempDir;

use super::{
    Cli, Command, ExitStatus, OperatorCommand, RunContext, authorize_from_exe, install_from_exe,
    process_command, remove_password_env, report_authorize, run,
};
use crate::authorize::AuthorizeOutcome;
use crate::config::{self, Platform};

/// Return no environment value.
fn no_env(_key: &str) -> Option<String> {
    None
}

/// Return the home directory and no data directory.
fn home_only_env(home: &Path) -> impl Fn(&str) -> Option<String> {
    let home = home.to_string_lossy().into_owned();
    move |key: &str| (key == "HOME").then(|| home.clone())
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

/// Build the `install` arguments with the platform default config.
fn install_cli() -> Cli {
    Cli::try_parse_from(["sagemcom-daemon", "install"]).expect("the install arguments parse")
}

/// Build the environment of one install that reads the repository templates.
fn install_env(home: &Path) -> impl Fn(&str) -> Option<String> {
    let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging");
    let pairs = [
        ("HOME", home.to_string_lossy().into_owned()),
        (
            "SAGEMCOM_DATA_DIR",
            packaging.to_string_lossy().into_owned(),
        ),
    ];
    move |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.clone())
    }
}

/// Return the service file that `install` writes for the current platform.
fn installed_service_file(home: &Path) -> PathBuf {
    match crate::config::current_platform() {
        Platform::MacOs => home.join("Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist"),
        Platform::Linux => home.join(".config/systemd/user/sagemcom-daemon.service"),
    }
}

/// Build the platform, CLI and binary of one operator command.
fn operator<'a>(platform: Platform, cli: &'a Cli, exe: &'a Path) -> OperatorCommand<'a> {
    OperatorCommand { platform, cli, exe }
}

/// Run one install for an explicit binary and capture both streams.
fn install_with(
    exe: &Path,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<(ExitStatus, String, String), Box<dyn Error>> {
    let cli = install_cli();
    let command = operator(config::current_platform(), &cli, exe);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let status = {
        let mut context = RunContext {
            env,
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        install_from_exe(&command, &mut context)?
    };
    Ok((
        status,
        String::from_utf8(stdout)?,
        String::from_utf8(stderr)?,
    ))
}

/// Run one install on an explicit platform and capture both streams.
fn install_on(
    platform: Platform,
    exe: &Path,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<(ExitStatus, String, String), Box<dyn Error>> {
    let cli = install_cli();
    let command = operator(platform, &cli, exe);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let status = {
        let mut context = RunContext {
            env,
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        install_from_exe(&command, &mut context)?
    };
    Ok((
        status,
        String::from_utf8(stdout)?,
        String::from_utf8(stderr)?,
    ))
}

/// Run one authorize command and capture both streams.
fn authorize_with(
    command: &OperatorCommand<'_>,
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
        authorize_from_exe(command, &mut context)?
    };
    Ok((
        status,
        String::from_utf8(stdout)?,
        String::from_utf8(stderr)?,
    ))
}

/// Report one authorize outcome and capture both streams.
fn report_with(outcome: AuthorizeOutcome) -> Result<(ExitStatus, String, String), Box<dyn Error>> {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let status = {
        let mut context = RunContext {
            env: &no_env,
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        report_authorize(outcome, &mut context)?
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

#[test]
fn test_cli_install_renders_the_bundle_path() -> Result<(), Box<dyn Error>> {
    // Arrange — a temporary home, a running binary and the app bundle beside it.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let home = root.join("home");
    fs::create_dir_all(&home)?;
    let exe = root.join("bin/sagemcom-daemon");
    fs::create_dir_all(exe.parent().expect("the exe has a parent"))?;
    fs::write(&exe, "")?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon");
    fs::create_dir_all(bundle.parent().expect("the bundle has a parent"))?;
    fs::write(&bundle, "")?;
    let env = install_env(&home);

    // Act
    let (status, _, _) = install_with(&exe, &env)?;

    // Assert — the service runs the bundle, never the bare binary.
    assert_eq!(status, ExitStatus::Success);
    let service = fs::read_to_string(installed_service_file(&home))?;
    assert!(
        service.contains(&bundle.display().to_string()),
        "service: {service}"
    );
    assert!(
        !service.contains(&exe.display().to_string()),
        "service: {service}"
    );
    Ok(())
}

#[test]
fn test_cli_install_reads_the_template_from_the_running_binary() -> Result<(), Box<dyn Error>> {
    // Arrange — the package keeps the template under the prefix of the
    // running binary and the bundle under libexec.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let home = root.join("home");
    fs::create_dir_all(&home)?;
    let exe = root.join("bin/sagemcom-daemon");
    fs::create_dir_all(exe.parent().expect("the exe has a parent"))?;
    fs::write(&exe, "")?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon");
    fs::create_dir_all(bundle.parent().expect("the bundle has a parent"))?;
    fs::write(&bundle, "")?;
    let packaging = root.join("share/sagemcom/packaging");
    fs::create_dir_all(&packaging)?;
    let template = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packaging/ca.buckaway.sagemcom-daemon.plist.in");
    fs::copy(
        template,
        packaging.join("ca.buckaway.sagemcom-daemon.plist.in"),
    )?;
    let env = home_only_env(&home);

    // Act
    let (status, _, _) = install_on(Platform::MacOs, &exe, &env)?;

    // Assert — the template came from the running prefix, and the plist runs
    // the bundle instead of the running binary.
    let target = home.join("Library/LaunchAgents/ca.buckaway.sagemcom-daemon.plist");
    let service = fs::read_to_string(target)?;
    assert_eq!(status, ExitStatus::Success);
    assert!(
        service.contains(&format!("<string>{}</string>", bundle.display())),
        "service: {service}"
    );
    assert!(
        !service.contains(&format!("<string>{}</string>", exe.display())),
        "service: {service}"
    );
    Ok(())
}

#[test]
fn test_cli_install_without_home_exits_two() -> Result<(), Box<dyn Error>> {
    // Arrange — no HOME, so the install cannot resolve its target.
    let cli = install_cli();

    // Act
    let (status, _, stderr) = run_with(&cli, &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Usage);
    assert!(
        stderr.contains("cannot resolve the home directory"),
        "stderr: {stderr}"
    );
    Ok(())
}

#[test]
fn test_cli_parses_authorize_local_network_flag() -> Result<(), Box<dyn Error>> {
    // Act
    let cli = Cli::try_parse_from(["sagemcom-daemon", "--authorize-local-network"])?;

    // Assert
    assert!(cli.authorize_local_network);
    assert!(cli.command.is_none());
    Ok(())
}

#[test]
fn test_cli_parse_authorize_flag_with_a_subcommand_keeps_the_subcommand()
-> Result<(), Box<dyn Error>> {
    // Act
    let cli = Cli::try_parse_from(["sagemcom-daemon", "--authorize-local-network", "start"])?;

    // Assert — the internal flag loses to the named subcommand.
    assert!(cli.authorize_local_network);
    assert!(matches!(cli.command, Some(Command::Start)));
    Ok(())
}

#[test]
fn test_cli_authorize_local_network_defaults_to_false() -> Result<(), Box<dyn Error>> {
    // Act
    let cli = Cli::try_parse_from(["sagemcom-daemon", "start"])?;

    // Assert
    assert!(!cli.authorize_local_network);
    Ok(())
}

#[test]
fn test_cli_parses_authorize_subcommand() -> Result<(), Box<dyn Error>> {
    // Act
    let cli = Cli::try_parse_from(["sagemcom-daemon", "authorize"])?;

    // Assert
    assert!(matches!(cli.command, Some(Command::Authorize)));
    Ok(())
}

#[test]
fn test_cli_authorize_flag_is_hidden_from_help() {
    // Arrange
    let mut command = Cli::command();

    // Act
    let help = command.render_long_help().to_string();

    // Assert
    assert!(!help.contains("authorize-local-network"), "help: {help}");
}

#[test]
fn test_cli_install_prints_the_authorize_hint_on_macos() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let home = root.join("home");
    fs::create_dir_all(&home)?;
    let exe = root.join("bin/sagemcom-daemon");
    fs::create_dir_all(exe.parent().expect("the exe has a parent"))?;
    fs::write(&exe, "")?;
    let bundle = root.join("libexec/sagemcom/sagemcom-daemon.app/Contents/MacOS/sagemcom-daemon");
    fs::create_dir_all(bundle.parent().expect("the bundle has a parent"))?;
    fs::write(&bundle, "")?;
    let env = install_env(&home);

    // Act
    let (status, stdout, _) = install_on(Platform::MacOs, &exe, &env)?;

    // Assert
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(lines.len(), 2);
    assert_eq!(
        lines.first(),
        Some(&"run `sagemcom-daemon authorize` to grant Local Network access")
    );
    assert!(
        lines
            .get(1)
            .is_some_and(|line| line.starts_with("launchctl bootstrap gui/")),
        "stdout: {stdout}"
    );
    Ok(())
}

#[test]
fn test_cli_install_omits_the_authorize_hint_without_a_bundle() -> Result<(), Box<dyn Error>> {
    // Arrange — a source build has no app bundle to authorize.
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let home = root.join("home");
    fs::create_dir_all(&home)?;
    let exe = root.join("bin/sagemcom-daemon");
    fs::create_dir_all(exe.parent().expect("the exe has a parent"))?;
    fs::write(&exe, "")?;
    let env = install_env(&home);

    // Act
    let (status, stdout, _) = install_on(Platform::MacOs, &exe, &env)?;

    // Assert — no bundle means no authorize command to print.
    assert_eq!(status, ExitStatus::Success);
    assert!(!stdout.contains("authorize"), "stdout: {stdout}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 1);
    assert!(
        lines
            .first()
            .is_some_and(|line| line.starts_with("launchctl bootstrap gui/"))
    );
    Ok(())
}

#[test]
fn test_cli_install_omits_the_authorize_hint_on_linux() -> Result<(), Box<dyn Error>> {
    // Arrange
    let dir = TempDir::new()?;
    let root = dir.path().canonicalize()?;
    let home = root.join("home");
    fs::create_dir_all(&home)?;
    let exe = root.join("bin/sagemcom-daemon");
    fs::create_dir_all(exe.parent().expect("the exe has a parent"))?;
    fs::write(&exe, "")?;
    let env = install_env(&home);

    // Act
    let (status, stdout, _) = install_on(Platform::Linux, &exe, &env)?;

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(
        stdout,
        "systemctl --user daemon-reload && systemctl --user enable --now sagemcom-daemon\n"
    );
    Ok(())
}

#[test]
fn test_cli_authorize_on_linux_prints_not_required() -> Result<(), Box<dyn Error>> {
    // Arrange
    let cli = Cli::try_parse_from(["sagemcom-daemon", "authorize"])?;
    let command = operator(Platform::Linux, &cli, Path::new("/bin/sagemcom-daemon"));

    // Act
    let (status, stdout, stderr) = authorize_with(&command, &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(
        stdout,
        "local network access is not required on this platform\n"
    );
    assert_eq!(stderr, "");
    Ok(())
}

#[test]
fn test_cli_authorize_without_a_bundle_prints_the_error() -> Result<(), Box<dyn Error>> {
    // Arrange
    let cli = Cli::try_parse_from(["sagemcom-daemon", "authorize"])?;
    let command = operator(Platform::MacOs, &cli, Path::new("/tmp/bin/sagemcom-daemon"));

    // Act
    let (status, stdout, stderr) = authorize_with(&command, &no_env)?;

    // Assert
    assert_eq!(status, ExitStatus::Network);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "error: no sagemcom-daemon.app bundle is installed; install the package first\n"
    );
    Ok(())
}

#[test]
fn test_cli_authorize_granted_prints_success() -> Result<(), Box<dyn Error>> {
    // Act
    let (status, stdout, stderr) = report_with(AuthorizeOutcome::Granted)?;

    // Assert
    assert_eq!(status, ExitStatus::Success);
    assert_eq!(stdout, "local network access granted\n");
    assert_eq!(stderr, "");
    Ok(())
}

#[test]
fn test_cli_authorize_denied_prints_the_settings_hint() -> Result<(), Box<dyn Error>> {
    // Act
    let (status, stdout, stderr) = report_with(AuthorizeOutcome::Denied)?;

    // Assert
    assert_eq!(status, ExitStatus::Network);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "error: Local Network access was not granted; enable Sagemcom Daemon in System Settings → Privacy & Security → Local Network, then run sagemcom-daemon start\n"
    );
    Ok(())
}

#[test]
fn test_cli_authorize_launch_failure_prints_the_error_and_exits_one() -> Result<(), Box<dyn Error>>
{
    // Act
    let (status, stdout, stderr) = report_with(AuthorizeOutcome::LaunchFailed {
        message: "open failed".to_owned(),
    })?;

    // Assert
    assert_eq!(status, ExitStatus::Failure);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "error: could not launch the sagemcom-daemon app bundle: open failed\n"
    );
    Ok(())
}

#[test]
fn test_cli_authorize_unresolvable_config_returns_usage() -> Result<(), Box<dyn Error>> {
    // Arrange — a bundle override, no HOME, so the config path cannot resolve.
    let cli = Cli::try_parse_from(["sagemcom-daemon", "authorize"])?;
    let env = |key: &str| match key {
        "SAGEMCOM_DAEMON_BINARY" => Some("/opt/My.app/Contents/MacOS/sagemcom-daemon".to_owned()),
        _ => None,
    };
    let command = operator(Platform::MacOs, &cli, Path::new("/opt/bin/sagemcom-daemon"));

    // Act
    let (status, stdout, stderr) = authorize_with(&command, &env)?;

    // Assert
    assert_eq!(status, ExitStatus::Usage);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "error: cannot resolve the config path: set --config or HOME\n"
    );
    Ok(())
}

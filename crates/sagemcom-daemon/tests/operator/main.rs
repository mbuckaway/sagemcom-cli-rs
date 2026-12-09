// SPDX-License-Identifier: MIT

//! Guard tests for the operator daemon acceptance script.
//!
//! Every test drives only `--help`/`--dry-run` or a refusal path; none runs the
//! live sequence and none invokes the modem. `SAGEMCOM_BIN` points at a fake
//! that writes a marker, so a dry run that executed anything would be caught.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

/// Return the script path relative to this crate.
fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/operator/daemon-acceptance.sh")
}

/// Build the command with a fake binary that records any invocation.
fn command(directory: &TempDir) -> io::Result<Command> {
    let fake = directory.path().join("fake-sagemcom");
    fs::write(
        &fake,
        "#!/bin/bash\nprintf '%s' \"$*\" > \"$(dirname \"$0\")/invoked\"\n",
    )?;
    let mut permissions = fs::metadata(&fake)?.permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&fake, permissions)?;

    let mut command = Command::new("bash");
    command
        .arg(script())
        .env("SAGEMCOM_BIN", &fake)
        .env_remove("AGENT")
        .env_remove("CI")
        .env_remove("SAGEMCOM_SOCKET");
    Ok(command)
}

/// Return the captured stderr as text.
fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Return the captured stdout as text.
fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Return whether the fake binary ran.
fn invoked(directory: &TempDir) -> bool {
    directory.path().join("invoked").exists()
}

#[test]
fn test_operator_daemon_acceptance_refuses_agent() -> io::Result<()> {
    // Arrange
    let directory = TempDir::new()?;
    let mut command = command(&directory)?;
    command.env("AGENT", "1").arg("--i-am-the-operator");

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("AGENT"));
    assert!(!invoked(&directory));
    Ok(())
}

#[test]
fn test_operator_daemon_acceptance_refuses_ci() -> io::Result<()> {
    // Arrange
    let directory = TempDir::new()?;
    let mut command = command(&directory)?;
    command.env("CI", "1").arg("--i-am-the-operator");

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("CI"));
    assert!(!invoked(&directory));
    Ok(())
}

#[test]
fn test_operator_daemon_acceptance_agent_help_is_safe() -> io::Result<()> {
    // Arrange — an agent may read the contract, even with AGENT=1.
    let directory = TempDir::new()?;
    let mut command = command(&directory)?;
    command.env("AGENT", "1").arg("--help");

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert!(!invoked(&directory));
    Ok(())
}

#[test]
fn test_operator_daemon_acceptance_requires_operator_flag() -> io::Result<()> {
    // Arrange
    let directory = TempDir::new()?;
    let mut command = command(&directory)?;

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("operator"));
    assert!(!invoked(&directory));
    Ok(())
}

#[test]
fn test_operator_daemon_acceptance_dry_run_executes_nothing() -> io::Result<()> {
    // Arrange
    let directory = TempDir::new()?;
    let mut command = command(&directory)?;
    command.arg("--dry-run");

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    let printed = stdout(&output);
    assert!(printed.contains("DRY RUN"));
    assert!(printed.contains("daemon reboot --yes"));
    assert!(printed.contains("daemon status"));
    assert!(!printed.contains("check-now"));
    assert!(!invoked(&directory));
    Ok(())
}

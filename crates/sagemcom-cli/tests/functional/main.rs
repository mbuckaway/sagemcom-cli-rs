// SPDX-License-Identifier: MIT

//! Check the help, usage and error paths of the built `sagemcom` binary.

use assert_cmd::Command;

#[path = "../support/mod.rs"]
#[expect(
    dead_code,
    unreachable_pub,
    reason = "the functional tests use part of the shared fake modem surface"
)]
mod support;

use support::{FakeModem, Fixture};

#[test]
fn test_cli_root_help_exits_zero() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command.arg("--help").output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    Ok(())
}

#[test]
fn test_cli_root_help_lists_global_flags() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command.arg("--help").output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert!(stdout.contains("--host"));
    assert!(stdout.contains("--user"));
    assert!(stdout.contains("--password"));
    assert!(stdout.contains("--config"));
    Ok(())
}

#[test]
fn test_cli_get_help_exits_zero() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command.args(["get", "--help"]).output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    Ok(())
}

#[test]
fn test_cli_get_help_shows_the_xpath_argument() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command.args(["get", "--help"]).output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert!(stdout.contains("XPATH"));
    Ok(())
}

#[test]
fn test_cli_unknown_flag_exits_two() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command.args(["--bogus"]).output()?;

    // Assert
    assert_eq!(output.status.code(), Some(2));
    Ok(())
}

#[test]
fn test_cli_refused_connection_exits_five() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;
    command.args([
        "--host",
        "http://127.0.0.1:1",
        "--password",
        "fixture-input",
        "get",
        "Device/DeviceInfo/SerialNumber",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(output.stdout.as_slice(), b"");
    assert!(output.stderr.ends_with(b"\n"));
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("network")
    );
    Ok(())
}

#[test]
fn test_cli_auth_error_exits_three() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_login_reply(Fixture::LoginAuthError);
    let url = modem.url();
    let password = "fixture-input"; // ggignore — non-secret test fixture
    let mut command = Command::cargo_bin("sagemcom")?;
    command.args([
        "--host",
        url.as_str(),
        "--password",
        password,
        "get",
        "Device/DeviceInfo/SerialNumber",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout.as_slice(), b"");
    assert_eq!(
        output.stderr.as_slice(),
        b"{\"error\":{\"type\":\"authentication\",\"message\":\"authentication failed: XMO_AUTHENTICATION_ERR\"}}\n"
    );
    assert!(output.stderr.is_ascii());
    assert!(!String::from_utf8_lossy(&output.stderr).contains(password));
    Ok(())
}

/// Set the stderr envelope that a run without any password must print.
const NO_PASSWORD_STDERR: &str = concat!(
    r#"{"error":{"type":"authentication","message":"authentication failed: no password: set "#,
    r#"SAGEMCOM_PASSWORD (or SAGEMCOM_PW), a .env file, or --password"}}"#,
    "\n"
);

#[test]
fn test_cli_missing_password_exits_three() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let modem = runtime.block_on(FakeModem::start())?;
    let url = modem.url();
    let mut command = Command::cargo_bin("sagemcom")?;
    command
        .args([
            "--host",
            url.as_str(),
            "get",
            "Device/DeviceInfo/SerialNumber",
        ])
        .env_remove("SAGEMCOM_PASSWORD")
        .env_remove("SAGEMCOM_PW")
        .env_remove("SALTROUTER_PASSWORD")
        .env_remove("SALTROUTER_PW");

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout.as_slice(), b"");
    assert_eq!(output.stderr.as_slice(), NO_PASSWORD_STDERR.as_bytes());
    assert!(output.stderr.is_ascii());
    let envelope: serde_json::Value = serde_json::from_slice(&output.stderr)?;
    assert_eq!(
        envelope
            .pointer("/error/type")
            .and_then(serde_json::Value::as_str),
        Some("authentication")
    );
    let message = envelope
        .pointer("/error/message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    assert!(message.contains("no password"));
    assert!(!message.contains("SAGEMCOM_PASSWORD="));
    assert!(!message.contains("--password="));
    Ok(())
}

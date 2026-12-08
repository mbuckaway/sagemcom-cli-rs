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

/// Set the ten group subcommands that the root registers.
const GROUP_NAMES: [&str; 10] = [
    "host", "wifi", "dhcp", "portfw", "dmz", "upnp", "firewall", "ddns", "diag", "system",
];

/// Set the output flags that the root registers.
const OUTPUT_FLAGS: [&str; 9] = [
    "--output",
    "--fields",
    "--where",
    "--limit",
    "--show-secrets",
    "--dry-run",
    "--yes",
    "--timeout",
    "--no-cache",
];

/// Return the group names that one help text lists at the start of a line.
fn groups_in_help(help: &str) -> Vec<&'static str> {
    GROUP_NAMES
        .iter()
        .copied()
        .filter(|name| help.contains(&format!("\n  {name}")))
        .collect()
}

/// Return the output flags that one help text lists.
fn flags_in_help(help: &str) -> Vec<&'static str> {
    OUTPUT_FLAGS
        .iter()
        .copied()
        .filter(|flag| help.contains(flag))
        .collect()
}

/// Return the group names whose `--help` exits zero.
fn groups_with_help_exit_zero() -> Result<Vec<&'static str>, Box<dyn std::error::Error>> {
    let mut passed = Vec::new();
    for group in GROUP_NAMES {
        let output = Command::cargo_bin("sagemcom")?
            .args([group, "--help"])
            .output()?;
        if output.status.code() == Some(0) {
            passed.push(group);
        }
    }
    Ok(passed)
}

/// Return the exit code for one `--timeout` value.
fn timeout_exit_code(timeout: &str) -> Result<Option<i32>, Box<dyn std::error::Error>> {
    let output = Command::cargo_bin("sagemcom")?
        .args(["--timeout", timeout, "get", "Device/X"])
        .output()?;
    Ok(output.status.code())
}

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

#[test]
fn test_cli_root_help_lists_ten_groups() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command.arg("--help").output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(groups_in_help(&stdout), GROUP_NAMES.to_vec());
    Ok(())
}

#[test]
fn test_cli_root_help_lists_output_flags() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command.arg("--help").output()?;
    let stdout = String::from_utf8(output.stdout)?;

    // Assert
    assert_eq!(flags_in_help(&stdout), OUTPUT_FLAGS.to_vec());
    Ok(())
}

#[test]
fn test_cli_group_help_exits_zero() -> Result<(), Box<dyn std::error::Error>> {
    // Act
    let passed = groups_with_help_exit_zero()?;

    // Assert
    assert_eq!(passed, GROUP_NAMES.to_vec());
    Ok(())
}

#[test]
fn test_cli_global_flag_after_subcommand() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut command = Command::cargo_bin("sagemcom")?;

    // Act
    let output = command
        .args(["get", "Device/X", "--output", "json", "--help"])
        .output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    Ok(())
}

#[test]
fn test_cli_timeout_rejects_zero_and_negative() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let [zero, negative] = ["0", "-1"];

    // Act
    let codes = [timeout_exit_code(zero)?, timeout_exit_code(negative)?];

    // Assert
    assert_eq!(codes, [Some(2), Some(2)]);
    Ok(())
}

#[test]
fn test_cli_get_output_json_compact() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: the default format is compact JSON plus one trailing newline.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_get_reply(Fixture::XpathValueObject);
    let url = modem.url();
    let mut command = Command::cargo_bin("sagemcom")?;
    command.args([
        "--host",
        url.as_str(),
        "--password",
        "fixture-input", // ggignore — non-secret test fixture
        "get",
        "Device/DeviceInfo",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output.stdout.as_slice(),
        b"{\"serial\":\"A1B2\",\"up\":true}\n"
    );
    assert_eq!(output.stderr.as_slice(), b"");
    Ok(())
}

#[test]
fn test_cli_get_output_jsonl() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: a non-list value is one compact JSON row.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_get_reply(Fixture::XpathValueObject);
    let url = modem.url();
    let mut command = Command::cargo_bin("sagemcom")?;
    command.args([
        "--host",
        url.as_str(),
        "--password",
        "fixture-input", // ggignore — non-secret test fixture
        "--output",
        "jsonl",
        "get",
        "Device/DeviceInfo",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output.stdout.as_slice(),
        b"{\"serial\":\"A1B2\",\"up\":true}\n"
    );
    assert_eq!(output.stderr.as_slice(), b"");
    Ok(())
}

#[test]
fn test_cli_tz_is_pinned() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: the same read runs once with the inherited environment and
    // once with `TZ=UTC`; the output must not depend on the host locale.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_get_reply(Fixture::XpathValueObject);
    let url = modem.url();
    let expected = b"{\"serial\":\"A1B2\",\"up\":true}\n";

    let mut inherited = Command::cargo_bin("sagemcom")?;
    inherited.args([
        "--host",
        url.as_str(),
        "--password",
        "fixture-input", // ggignore — non-secret test fixture
        "get",
        "Device/DeviceInfo",
    ]);
    let mut utc = Command::cargo_bin("sagemcom")?;
    utc.args([
        "--host",
        url.as_str(),
        "--password",
        "fixture-input", // ggignore — non-secret test fixture
        "get",
        "Device/DeviceInfo",
    ])
    .env("TZ", "UTC");

    // Act
    let inherited_output = inherited.output()?;
    let utc_output = utc.output()?;

    // Assert
    assert_eq!(inherited_output.status.code(), Some(0));
    assert_eq!(utc_output.status.code(), Some(0));
    assert_eq!(inherited_output.stdout.as_slice(), expected);
    assert_eq!(
        utc_output.stdout.as_slice(),
        inherited_output.stdout.as_slice()
    );
    Ok(())
}

#[test]
fn test_cli_get_output_pretty() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut modem = runtime.block_on(FakeModem::start())?;
    modem.set_get_reply(Fixture::XpathValueObject);
    let url = modem.url();
    let mut command = Command::cargo_bin("sagemcom")?;
    command.args([
        "--host",
        url.as_str(),
        "--password",
        "fixture-input", // ggignore — non-secret test fixture
        "--output",
        "pretty",
        "get",
        "Device/DeviceInfo",
    ]);

    // Act
    let output = command.output()?;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output.stdout.as_slice(),
        b"{\n  \"serial\": \"A1B2\",\n  \"up\": true\n}\n"
    );
    assert_eq!(output.stderr.as_slice(), b"");
    Ok(())
}

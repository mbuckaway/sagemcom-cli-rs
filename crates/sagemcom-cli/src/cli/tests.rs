// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};

use clap::CommandFactory;
use clap::Parser;
use clap::error::ErrorKind;
use sagemcom_api::ApiError;

use super::{Cli, CliError, Command as CliCommand, GlobalArgs, build_transport, resolve_config};
use crate::config::ConfigFlags;

// A throwaway self-signed public test certificate. It was generated with
// `openssl req -x509 -newkey rsa:2048 -nodes -subj /CN=test -keyout k.pem
// -out c.pem -days 1`. The matching private key is deliberately not committed:
// the certificate is only a public trust anchor for this unit test.
const TEST_CERT_PEM: &str = "\
-----BEGIN CERTIFICATE-----
MIIC3jCCAcagAwIBAgIUNDZ82WI9UPiXYV2F0MZeNE//HJowDQYJKoZIhvcNAQEL
BQAwDzENMAsGA1UEAwwEdGVzdDAeFw0yNjEyMDYxODU5MzNaFw0yNjEyMDcxODU5
MzNaMA8xDTALBgNVBAMMBHRlc3QwggEiMA0GCSqGSIb3DQEBAQUAA4IBDwAwggEK
AoIBAQCScmnaawYxKigSrmVxpyyO4barng/xuXjgUiNJuVn+Hp7ijlfMHMmt7dJe
5prXDxYQjziaGu6dE0dL5XmmMCuZPjxASXWC+j1RO221tttLflX5px5ruSIw2cO4
kthKT0OY3wR6XpKtXPVv5QjWdCBVGCI4qm8Zvl5g/WtQDODv1p9wlrkm2ydo8HLR
AjTQoHXrL9hDQtO5N5wXlJsBOScwG13V6cDJNtQNTHjjhDUSeW9zOgxteB8WQYej
Q077mG6/vYbSdV8IFXf4dVuLWvW+voCblbF4+V3aF+kIjvukn2VvPWssG9n6yjEP
tpQysqgapAYPwNf2Q5g7YDSsw9+xAgMBAAGjMjAwMB0GA1UdDgQWBBT6yvOI8Cwk
rMRyGqN8fXRol1d0lzAPBgNVHRMBAf8EBTADAQH/MA0GCSqGSIb3DQEBCwUAA4IB
AQBJZgfrJaa/9EobQdDtcQUM7FQGpsEYozodmMSDnqdkmRX4Sl2wR+2dW9SZttzp
+JTvspoGNDh2edsGB1k8HTDfRbVROobBbBPGZvq31QGZ+f0U8HfOt08FsTagXjJP
U5UwWH9zNLEZZamYZIx60teHI8neqNv3bYi4XIDQ5JXhkQUdojF6B4u+5TcJZmjh
ubsYrZf5rUJQcS57hNXaKrjC3g9Ywbq9AM+uc61sIDbywpObyiLdMsHofY55t4Mb
dZpmVn/z/oWEZgRcccCk62Hj2ApCSuy1cypvBCtkdIcnFUMYCGqxgjWX2TicVoo8
W/av0Ut6f2UZN7HnhQDXmm0c
-----END CERTIFICATE-----
";

fn write_temp_pem(name: &str, contents: &[u8]) -> Result<PathBuf, std::io::Error> {
    let path = std::env::temp_dir().join(format!("sagemcom-cli-{name}-{}.pem", std::process::id()));
    std::fs::write(&path, contents)?;
    Ok(path)
}

fn remove_temp_pem(path: &Path) -> Result<(), std::io::Error> {
    std::fs::remove_file(path)
}

#[test]
fn test_cli_tls_flags_parse_in_forward_order() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "--ca-cert", "x", "--insecure", "get", "/Device"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.ca_cert, Some(PathBuf::from("x")));
    assert!(cli.global.insecure);
    Ok(())
}

#[test]
fn test_cli_tls_flags_parse_in_reverse_order() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "--insecure", "--ca-cert", "x", "get", "/Device"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.ca_cert, Some(PathBuf::from("x")));
    assert!(cli.global.insecure);
    Ok(())
}

#[test]
fn test_cli_command_definition_is_valid() {
    // Arrange
    let command = Cli::command();

    // Act
    let name = command.get_name().to_owned();
    command.debug_assert();

    // Assert
    assert_eq!(name, "sagemcom");
}

#[test]
fn test_cli_get_parses_xpath() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "get", "Device/DeviceInfo/SerialNumber"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Get { xpath } if xpath == "Device/DeviceInfo/SerialNumber"
    ));
    Ok(())
}

#[test]
fn test_cli_global_flags_before_subcommand_parse() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "--host",
        "10.0.0.2",
        "--user",
        "ada",
        "--password",
        "pw",
        "--config",
        "cli.toml",
        "--env-file",
        "creds.env",
        "get",
        "/Device",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.host.as_deref(), Some("10.0.0.2"));
    assert_eq!(cli.global.user.as_deref(), Some("ada"));
    assert_eq!(cli.global.password.as_deref(), Some("pw"));
    assert_eq!(cli.global.config, Some(PathBuf::from("cli.toml")));
    assert_eq!(cli.global.env_file, Some(PathBuf::from("creds.env")));
    Ok(())
}

#[test]
fn test_cli_global_flags_after_subcommand_parse() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "get",
        "/Device",
        "--host",
        "10.0.0.2",
        "--user",
        "ada",
        "--password",
        "pw",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.host.as_deref(), Some("10.0.0.2"));
    assert_eq!(cli.global.user.as_deref(), Some("ada"));
    assert_eq!(cli.global.password.as_deref(), Some("pw"));
    Ok(())
}

#[test]
fn test_cli_get_without_xpath_is_usage_error() {
    // Arrange
    let argv = ["sagemcom", "get"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_unknown_flag_is_usage_error() {
    // Arrange
    let argv = ["sagemcom", "--bogus", "get", "/Device"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_root_help_exits_zero() {
    // Arrange
    let argv = ["sagemcom", "--help"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.as_ref().map(clap::Error::exit_code), Some(0));
    assert!(matches!(
        error.as_ref().map(clap::Error::kind),
        Some(ErrorKind::DisplayHelp)
    ));
}

#[test]
fn test_cli_root_help_lists_global_flags() {
    // Arrange
    let argv = ["sagemcom", "--help"];

    // Act
    let help = Cli::try_parse_from(argv)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    // Assert
    assert!(help.contains("--host"));
    assert!(help.contains("--user"));
    assert!(help.contains("--password"));
    assert!(help.contains("--config"));
    assert!(help.contains("--env-file"));
    assert!(help.contains("--ca-cert"));
    assert!(help.contains("--insecure"));
}

#[test]
fn test_cli_get_help_exits_zero() {
    // Arrange
    let argv = ["sagemcom", "get", "--help"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.as_ref().map(clap::Error::exit_code), Some(0));
    assert!(matches!(
        error.as_ref().map(clap::Error::kind),
        Some(ErrorKind::DisplayHelp)
    ));
}

#[test]
fn test_cli_get_help_shows_the_xpath_argument() {
    // Arrange
    let argv = ["sagemcom", "get", "--help"];

    // Act
    let help = Cli::try_parse_from(argv)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    // Assert
    assert!(help.contains("XPATH"));
}

#[test]
fn test_cli_help_shows_no_password_default() {
    // Arrange
    let argv = ["sagemcom", "--help"];

    // Act
    let help = Cli::try_parse_from(argv)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    // Assert
    assert!(help.contains("--password <PASSWORD>"));
    assert!(!help.contains("default:"));
}

#[test]
fn test_cli_config_flags_carry_host_user_and_password() {
    // Arrange
    let global = GlobalArgs {
        host: Some("h".to_owned()),
        user: Some("u".to_owned()),
        password: Some("p".to_owned()),
        ..GlobalArgs::default()
    };

    // Act
    let flags = global.config_flags();

    // Assert
    assert_eq!(
        flags,
        ConfigFlags {
            host: Some("h".to_owned()),
            user: Some("u".to_owned()),
            password: Some("p".to_owned()),
        }
    );
}

#[test]
fn test_cli_config_flags_default_to_none() {
    // Arrange
    let global = GlobalArgs::default();

    // Act
    let flags = global.config_flags();

    // Assert
    assert_eq!(flags, ConfigFlags::default());
}

#[test]
fn test_cli_resolve_config_uses_flag_host_and_user() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let global = GlobalArgs {
        host: Some("flag-host".to_owned()),
        user: Some("flag-user".to_owned()),
        ..GlobalArgs::default()
    };

    // Act
    let resolved = resolve_config(&global)?;

    // Assert
    assert_eq!(resolved.config.host, "flag-host");
    assert_eq!(resolved.config.user, "flag-user");
    Ok(())
}

#[test]
fn test_cli_resolve_config_unreadable_file_is_usage_error() {
    // Arrange: a directory is not a readable TOML file.
    let global = GlobalArgs {
        config: Some(std::env::temp_dir()),
        ..GlobalArgs::default()
    };

    // Act
    let result = resolve_config(&global);

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
}

#[test]
fn test_cli_api_timeout_maps_to_five() {
    // Arrange
    let error = CliError::from(ApiError::Timeout);

    // Act
    let code = error.exit_code();

    // Assert
    assert_eq!(code, 5);
    assert!(matches!(error, CliError::Api(ApiError::Timeout)));
}

#[test]
fn test_cli_build_transport_without_tls_flags_keeps_verification()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let args = GlobalArgs::default();

    // Act
    let transport = build_transport(&args)?;

    // Assert
    assert_eq!(transport.trust_anchor_count(), 0);
    assert!(!transport.accepts_invalid_certs());
    Ok(())
}

#[test]
fn test_cli_ca_cert_adds_trust_anchor() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_temp_pem("valid", TEST_CERT_PEM.as_bytes())?;
    let args = GlobalArgs {
        ca_cert: Some(path.clone()),
        ..GlobalArgs::default()
    };

    // Act
    let transport = build_transport(&args);
    remove_temp_pem(&path)?;
    let transport = transport?;

    // Assert
    assert_eq!(transport.trust_anchor_count(), 1);
    Ok(())
}

#[test]
fn test_cli_insecure_sets_danger_accept_invalid_certs() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let args = GlobalArgs {
        insecure: true,
        ..GlobalArgs::default()
    };

    // Act
    let transport = build_transport(&args)?;

    // Assert
    assert!(transport.accepts_invalid_certs());
    Ok(())
}

#[test]
fn test_cli_unreadable_ca_cert_is_usage_error() {
    // Arrange
    let args = GlobalArgs {
        ca_cert: Some(PathBuf::from("/nonexistent/sagemcom-cli/ca.pem")),
        ..GlobalArgs::default()
    };

    // Act
    let result = build_transport(&args);

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
}

#[test]
fn test_cli_invalid_pem_is_usage_error() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_temp_pem("invalid", b"not a pem")?;
    let args = GlobalArgs {
        ca_cert: Some(path.clone()),
        ..GlobalArgs::default()
    };

    // Act
    let result = build_transport(&args);
    remove_temp_pem(&path)?;

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
    Ok(())
}

#[test]
fn test_cli_malformed_certificate_pem_is_usage_error() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: a PEM block whose body is not a certificate.
    let path = write_temp_pem(
        "malformed",
        b"-----BEGIN CERTIFICATE-----\nnot a certificate\n-----END CERTIFICATE-----\n",
    )?;
    let args = GlobalArgs {
        ca_cert: Some(path.clone()),
        ..GlobalArgs::default()
    };

    // Act
    let result = build_transport(&args);
    remove_temp_pem(&path)?;

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
    Ok(())
}

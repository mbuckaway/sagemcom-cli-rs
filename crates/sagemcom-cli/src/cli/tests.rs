// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};

use clap::Parser;

use super::{Cli, CliError, GlobalArgs, build_transport};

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
    let argv = ["sagemcom", "--ca-cert", "x", "--insecure"];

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
    let argv = ["sagemcom", "--insecure", "--ca-cert", "x"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.ca_cert, Some(PathBuf::from("x")));
    assert!(cli.global.insecure);
    Ok(())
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
        insecure: false,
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
        ca_cert: None,
        insecure: true,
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
        insecure: false,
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
        insecure: false,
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
        insecure: false,
    };

    // Act
    let result = build_transport(&args);
    remove_temp_pem(&path)?;

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
    Ok(())
}

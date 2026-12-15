// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Parser;
use clap::error::ErrorKind;
use clap::{CommandFactory, ValueEnum};
use sagemcom_api::{ApiError, ApiMode, EncryptionMethod, SessionState, TransportError};
use sagemcom_config::{
    ColorMode, ColorName, ColorsConfig, Config, HiddenString, OutputFormat, Protocol,
};
use serde_json::json;

use super::{
    Cli, CliError, ColorChoice, Command as CliCommand, DaemonCommand, DaemonConfigCommand,
    DdnsCommand, DhcpCommand, DiagCommand, DmzCommand, DnsCommand, FirewallCommand, Format,
    GlobalArgs, HiddenValue, HostCommand, LedsMode, MacFilterCommand, NO_PASSWORD, PortfwCommand,
    ResolvedConfig, SteeringCommand, SystemCommand, TimeCommand, UpnpCommand, WifiCommand,
    api_mode, build_client_with_cache_dir, build_transport, clear_cache, clears_cache,
    client_config, color_enabled, color_mode_from_choice, connection_timeout, effective_color_mode,
    finish, flag_pair, format_from_config, output_options, parse_firewall_level, parse_proto,
    resolve_config, run, save_session, split_fields,
};
use crate::cache::CachedSession;
use crate::config::ConfigFlags;
use crate::output::human::{HumanRender, HumanView, Palette};
use crate::output::{self, OutputOptions};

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

/// Hold one temporary cache directory that removes itself on drop.
struct TempCacheDir {
    path: PathBuf,
}

impl TempCacheDir {
    fn new(label: &str) -> Result<Self, std::io::Error> {
        let path = std::env::temp_dir().join(format!(
            "sagemcom-cli-client-{}-{label}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempCacheDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn test_cli_removed_timeout_flag_is_usage_error() {
    // Arrange
    let argv = ["sagemcom", "--timeout", "5", "get", "/Device"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_removed_min_request_interval_flag_is_usage_error() {
    // Arrange
    let argv = [
        "sagemcom",
        "--min-request-interval-ms",
        "0",
        "get",
        "/Device",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_removed_env_file_flag_is_usage_error() {
    // Arrange
    let argv = ["sagemcom", "--env-file", "creds.env", "get", "/Device"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_removed_ca_cert_flag_is_usage_error() {
    // Arrange
    let argv = ["sagemcom", "--ca-cert", "ca.pem", "get", "/Device"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_removed_insecure_flag_is_usage_error() {
    // Arrange
    let argv = ["sagemcom", "--insecure", "get", "/Device"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_removed_socket_flag_is_usage_error() {
    // Arrange
    let argv = ["sagemcom", "daemon", "status", "--socket", "/tmp/d.sock"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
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
fn test_cli_daemon_status_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "daemon", "status"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Daemon {
            command: DaemonCommand::Status,
        }
    ));
    Ok(())
}

#[test]
fn test_cli_daemon_config_show_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "daemon", "config", "show"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Daemon {
            command: DaemonCommand::Config {
                command: DaemonConfigCommand::Show,
            },
        }
    ));
    Ok(())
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
        CliCommand::Get { xpaths } if xpaths == vec!["Device/DeviceInfo/SerialNumber".to_owned()]
    ));
    Ok(())
}

#[test]
fn test_cli_get_parses_several_xpaths() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "get", "Device/A", "Device/B", "Device/C"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Get { xpaths }
            if xpaths
                == vec![
                    "Device/A".to_owned(),
                    "Device/B".to_owned(),
                    "Device/C".to_owned()
                ]
    ));
    Ok(())
}

#[test]
fn test_cli_tree_defaults_to_device_and_depth_one() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the oracle defaults are `Device` and `1` (`cli.py:336-338`).
    let argv = ["sagemcom", "tree"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Tree { xpath, depth } if xpath == "Device" && depth == 1
    ));
    Ok(())
}

#[test]
fn test_cli_tree_parses_xpath_and_depth() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "tree", "Device/Hosts", "-d", "3"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Tree { xpath, depth } if xpath == "Device/Hosts" && depth == 3
    ));
    Ok(())
}

#[test]
fn test_cli_describe_parses_several_xpaths() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "describe", "Device/A", "Device/B"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Describe { xpaths }
            if xpaths == vec!["Device/A".to_owned(), "Device/B".to_owned()]
    ));
    Ok(())
}

#[test]
fn test_cli_describe_without_xpath_is_usage_error() {
    // Arrange
    let argv = ["sagemcom", "describe"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_commands_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "commands"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Commands));
    Ok(())
}

#[test]
fn test_cli_paths_parses_terms() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "paths", "wifi", "portmappings"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Paths { terms }
            if terms == vec!["wifi".to_owned(), "portmappings".to_owned()]
    ));
    Ok(())
}

#[test]
fn test_cli_paths_without_terms_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the oracle accepts zero terms (`nargs=-1`, `cli.py:297`).
    let argv = ["sagemcom", "paths"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Paths { terms } if terms.is_empty()));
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
        "config.toml",
        "get",
        "/Device",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.host.as_deref(), Some("10.0.0.2"));
    assert_eq!(cli.global.user.as_deref(), Some("ada"));
    assert_eq!(
        cli.global.password.as_ref().map(HiddenValue::expose),
        Some("pw")
    );
    assert_eq!(cli.global.config, Some(PathBuf::from("config.toml")));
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
    assert_eq!(
        cli.global.password.as_ref().map(HiddenValue::expose),
        Some("pw")
    );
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
    assert!(help.contains("--color"));
    assert!(!help.contains("--env-file"));
    assert!(!help.contains("--ca-cert"));
    assert!(!help.contains("--insecure"));
    assert!(!help.contains("--timeout"));
    assert!(!help.contains("--min-request-interval-ms"));
    assert!(!help.contains("--socket"));
}

#[test]
fn test_cli_help_documents_password_exposure() {
    // Arrange
    let argv = ["sagemcom", "--help"];

    // Act
    let help = Cli::try_parse_from(argv)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    // Assert
    assert!(help.contains("process list"));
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

    // Assert — the password has no default, so the configuration file owns it.
    // Clap renders a long option's default on its own line, so inspect the
    // block rather than the header line alone.
    let password_block = help
        .lines()
        .skip_while(|line| !line.contains("--password"))
        .take(3)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!password_block.contains("default:"));
}

#[test]
fn test_cli_config_flags_carry_host_user_and_password() {
    // Arrange
    let global = GlobalArgs {
        host: Some("h".to_owned()),
        user: Some("u".to_owned()),
        password: Some("p".into()),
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
            password: Some("p".into()),
            ..ConfigFlags::default()
        }
    );
}

#[test]
fn test_cli_config_flags_carry_config_path_and_output() {
    // Arrange
    let global = GlobalArgs {
        config: Some(PathBuf::from("/tmp/config.toml")),
        output: Some(Format::Tsv),
        ..GlobalArgs::default()
    };
    let untrusted = format!("{global:?}");

    // Act
    let flags = global.config_flags();

    // Assert
    assert_eq!(flags.config, Some(PathBuf::from("/tmp/config.toml")));
    assert_eq!(flags.output, Some(Format::Tsv));
    assert!(!untrusted.contains("env_file"));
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

/// Write one valid configuration with mode 0600 and return its path.
fn write_scoped_config(dir: &Path, host: &str, user: &str) -> Result<PathBuf, std::io::Error> {
    use std::os::unix::fs::PermissionsExt;
    let mut config = Config::default();
    config.modem.host = host.to_owned();
    config.modem.user = user.to_owned();
    config.modem.password = HiddenString::from("fixture-input");
    config.control.socket_path = "/sagemcom-cli-test-does-not-exist/daemon.sock".to_owned();
    let path = dir.join("config.toml");
    std::fs::write(&path, sagemcom_config::template::render(&config))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

#[test]
fn test_cli_resolve_config_uses_flag_host_and_user() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_scoped_config(dir.path(), "file-host", "file-user")?;
    let global = GlobalArgs {
        config: Some(path.clone()),
        host: Some("flag-host".to_owned()),
        user: Some("flag-user".to_owned()),
        ..GlobalArgs::default()
    };

    // Act
    let resolved = resolve_config(&global)?;

    // Assert
    assert_eq!(resolved.config.modem.host, "flag-host");
    assert_eq!(resolved.config.modem.user, "flag-user");
    assert_eq!(resolved.path, path);
    Ok(())
}

#[test]
fn test_cli_resolve_config_unreadable_file_is_configuration_error() {
    // Arrange: a directory is not a readable TOML file.
    let global = GlobalArgs {
        config: Some(std::env::temp_dir()),
        ..GlobalArgs::default()
    };

    // Act
    let result = resolve_config(&global);

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(8));
    assert!(matches!(result, Err(CliError::Config(_))));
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
    let timeout = Duration::from_secs(30);

    // Act
    let transport = build_transport(None, false, timeout)?;

    // Assert
    assert_eq!(transport.trust_anchor_count(), 0);
    assert!(!transport.accepts_invalid_certs());
    Ok(())
}

#[test]
fn test_cli_build_transport_applies_timeout() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let timeout = Duration::from_millis(1_500);

    // Act
    let transport = build_transport(None, false, timeout)?;

    // Assert
    assert_eq!(transport.timeout(), timeout);
    Ok(())
}

#[test]
fn test_cli_ca_cert_adds_trust_anchor() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_temp_pem("valid", TEST_CERT_PEM.as_bytes())?;

    // Act
    let transport = build_transport(Some(path.as_path()), false, Duration::from_secs(30));
    remove_temp_pem(&path)?;
    let transport = transport?;

    // Assert
    assert_eq!(transport.trust_anchor_count(), 1);
    Ok(())
}

#[test]
fn test_cli_insecure_sets_danger_accept_invalid_certs() -> Result<(), Box<dyn std::error::Error>> {
    // Act
    let transport = build_transport(None, true, Duration::from_secs(30))?;

    // Assert
    assert!(transport.accepts_invalid_certs());
    Ok(())
}

#[test]
fn test_cli_unreadable_ca_cert_is_usage_error() {
    // Arrange
    let path = Path::new("/nonexistent/sagemcom-cli/ca.pem");

    // Act
    let result = build_transport(Some(path), false, Duration::from_secs(30));

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
}

#[test]
fn test_cli_invalid_pem_is_usage_error() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_temp_pem("invalid", b"not a pem")?;

    // Act
    let result = build_transport(Some(path.as_path()), false, Duration::from_secs(30));
    remove_temp_pem(&path)?;

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
    Ok(())
}

#[test]
fn test_cli_global_args_debug_redacts_password() {
    // Arrange
    let global = GlobalArgs {
        password: Some("fixture-input".into()),
        ..GlobalArgs::default()
    };

    // Act
    let debug = format!("{global:?}");

    // Assert
    assert!(!debug.contains("fixture-input"));
    assert!(debug.contains("password: Some(\"***\")"));
}

#[test]
fn test_cli_global_args_debug_prints_none_password() {
    // Arrange
    let global = GlobalArgs::default();

    // Act
    let debug = format!("{global:?}");

    // Assert
    assert!(debug.contains("password: None"));
}

#[test]
fn test_cli_global_args_debug_prints_color() {
    // Arrange
    let global = GlobalArgs {
        color: Some(ColorChoice::Always),
        ..GlobalArgs::default()
    };

    // Act
    let debug = format!("{global:?}");

    // Assert
    assert!(debug.contains("color: Some(Always)"));
}

#[test]
fn test_cli_debug_redacts_password() {
    // Arrange
    let cli = Cli {
        global: GlobalArgs {
            password: Some("fixture-input".into()),
            ..GlobalArgs::default()
        },
        command: CliCommand::Get {
            xpaths: vec!["/Device".to_owned()],
        },
    };

    // Act
    let debug = format!("{cli:?}");

    // Assert
    assert!(!debug.contains("fixture-input"));
    assert!(debug.contains("password: Some(\"***\")"));
}

#[test]
fn test_cli_debug_prints_none_password() {
    // Arrange
    let cli = Cli {
        global: GlobalArgs::default(),
        command: CliCommand::Get {
            xpaths: vec!["/Device".to_owned()],
        },
    };

    // Act
    let debug = format!("{cli:?}");

    // Assert
    assert!(debug.contains("password: None"));
}

#[test]
fn test_cli_transport_error_maps_to_usage() {
    // Arrange: only a build-time TLS fault reaches this mapping.
    let error = CliError::from(TransportError::Tls("bad pem".to_owned()));

    // Act
    let code = error.exit_code();

    // Assert
    assert_eq!(code, 2);
    assert_eq!(error, CliError::Usage("tls error: bad pem".to_owned()));
}

/// Return one resolved configuration with the given password.
fn resolved_config(password: Option<&str>) -> ResolvedConfig {
    let mut config = Config::default();
    config.modem.host = "flag-host".to_owned();
    config.modem.user = "flag-user".to_owned();
    config.modem.password = HiddenString::from(password.unwrap_or_default());
    config.modem.protocol = Protocol::Legacy;
    config.control.socket_path = "/sagemcom-cli-test-does-not-exist/daemon.sock".to_owned();
    ResolvedConfig {
        config,
        path: PathBuf::from("/tmp/config.toml"),
    }
}

#[test]
fn test_cli_build_client_without_password_returns_authentication_error() {
    // Arrange
    let global = GlobalArgs::default();
    let resolved = resolved_config(None);

    // Act
    let error = build_client_with_cache_dir(&global, &resolved, None).err();

    // Assert
    assert_eq!(
        error,
        Some(CliError::Api(ApiError::Authentication(
            NO_PASSWORD.to_owned()
        )))
    );
}

#[test]
fn test_cli_build_client_no_cache_skips_the_cache() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempCacheDir::new("no-cache")?;
    let global = GlobalArgs {
        no_cache: true,
        ..GlobalArgs::default()
    };
    let resolved = resolved_config(Some("fixture-input"));

    // Act
    let built = build_client_with_cache_dir(&global, &resolved, Some(dir.path()))?;

    // Assert
    assert!(built.cache.is_none());
    assert_eq!(built.warning, None);
    assert!(!dir.path().join("cache.key").exists());
    Ok(())
}

#[test]
fn test_cli_build_client_without_directory_skips_the_cache()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let global = GlobalArgs::default();
    let resolved = resolved_config(Some("fixture-input"));

    // Act
    let built = build_client_with_cache_dir(&global, &resolved, None)?;

    // Assert
    assert!(built.cache.is_none());
    assert_eq!(built.warning, None);
    Ok(())
}

#[test]
fn test_cli_build_client_opens_the_cache() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempCacheDir::new("open")?;
    let global = GlobalArgs::default();
    let resolved = resolved_config(Some("fixture-input"));

    // Act
    let built = build_client_with_cache_dir(&global, &resolved, Some(dir.path()))?;

    // Assert
    assert!(built.cache.is_some());
    assert_eq!(built.warning, None);
    assert!(dir.path().join("cache.key").exists());
    Ok(())
}

#[test]
fn test_cli_build_client_restores_cached_session() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempCacheDir::new("restore")?;
    let global = GlobalArgs::default();
    let resolved = resolved_config(Some("fixture-input"));
    let first = build_client_with_cache_dir(&global, &resolved, Some(dir.path()))?;
    let cache = first.cache.as_ref().ok_or("the cache is enabled")?;
    let state = SessionState {
        session_id: 7,
        nonce: "server-nonce".to_owned(),
        request_id: 3,
    };
    cache.save(&CachedSession {
        state: state.clone(),
        created: 0.0,
    })?;

    // Act
    let second = build_client_with_cache_dir(&global, &resolved, Some(dir.path()))?;

    // Assert
    assert!(second.client.is_logged_in());
    assert_eq!(second.client.session_state(), state);
    Ok(())
}

#[test]
fn test_cli_build_client_bad_key_warns() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — 64 characters, but not hexadecimal.
    let dir = TempCacheDir::new("bad-key")?;
    let key_path = dir.path().join("cache.key");
    std::fs::write(&key_path, "z".repeat(64))?;
    std::fs::set_permissions(
        &key_path,
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )?;
    let global = GlobalArgs::default();
    let resolved = resolved_config(Some("fixture-input"));

    // Act
    let built = build_client_with_cache_dir(&global, &resolved, Some(dir.path()))?;

    // Assert
    assert!(built.cache.is_none());
    assert_eq!(
        built.warning,
        Some("session cache disabled: the cache key is not valid hex".to_owned())
    );
    Ok(())
}

#[test]
fn test_cli_save_session_writes_only_with_a_cache() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = TempCacheDir::new("save-session")?;
    let global = GlobalArgs::default();
    let resolved = resolved_config(Some("fixture-input"));
    let built = build_client_with_cache_dir(&global, &resolved, Some(dir.path()))?;
    let cache = built.cache.as_ref().ok_or("the cache is enabled")?;
    let state = SessionState {
        session_id: 9,
        nonce: "server-nonce".to_owned(),
        request_id: 1,
    };

    // Act
    let no_cache = save_session(None, state.clone());
    let saved = save_session(Some(cache), state.clone());

    // Assert
    assert_eq!(no_cache, None);
    assert_eq!(saved, None);
    assert_eq!(cache.load().map(|session| session.state), Some(state));
    Ok(())
}

#[test]
fn test_cli_save_session_failure_warns() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — replace the cache directory with a file so the write fails.
    let dir = TempCacheDir::new("save-session-failure")?;
    let global = GlobalArgs::default();
    let resolved = resolved_config(Some("fixture-input"));
    let built = build_client_with_cache_dir(&global, &resolved, Some(dir.path()))?;
    let cache = built.cache.as_ref().ok_or("the cache is enabled")?;
    let state = SessionState {
        session_id: 9,
        nonce: "server-nonce".to_owned(),
        request_id: 1,
    };
    std::fs::remove_dir_all(dir.path())?;
    std::fs::write(dir.path(), b"block the directory")?;

    // Act
    let warning = save_session(Some(cache), state);

    // Assert
    let warning = warning.ok_or("the failed write warns")?;
    assert!(
        warning.starts_with("session cache write failed: "),
        "unexpected warning: {warning}"
    );
    Ok(())
}

#[test]
fn test_cli_clear_cache_failure_warns() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — a directory where the session file belongs makes removal fail.
    let dir = TempCacheDir::new("clear-cache-failure")?;
    let global = GlobalArgs::default();
    let resolved = resolved_config(Some("fixture-input"));
    let built = build_client_with_cache_dir(&global, &resolved, Some(dir.path()))?;
    let cache = built.cache.as_ref().ok_or("the cache is enabled")?;
    std::fs::create_dir_all(cache.path())?;

    // Act
    let warning = clear_cache(Some(cache));

    // Assert
    let warning = warning.ok_or("the failed removal warns")?;
    assert!(
        warning.starts_with("session cache clear failed: "),
        "unexpected warning: {warning}"
    );
    Ok(())
}

#[test]
fn test_cli_clear_cache_without_cache_is_silent() {
    // Act
    let warning = clear_cache(None);

    // Assert
    assert_eq!(warning, None);
}

#[test]
fn test_cli_client_config_carries_host_user_and_password() {
    // Arrange
    let resolved = resolved_config(Some("fixture-input"));

    // Act
    let config = client_config(&resolved, "fixture-input");

    // Assert
    assert_eq!(config.host, "flag-host:80");
    assert_eq!(config.user, "flag-user");
    assert_eq!(config.password, "fixture-input");
    assert!(!config.saltrouter_compat);
    assert_eq!(config.authentication_method, EncryptionMethod::Sha512);
    assert_eq!(config.api_mode, ApiMode::Legacy);
    assert_eq!(config.min_request_interval, Duration::from_millis(500));
}

#[test]
fn test_cli_client_config_uses_configured_min_interval() {
    // Arrange
    let mut resolved = resolved_config(Some("fixture-input"));
    resolved.config.connection.min_request_interval_ms = 0;

    // Act
    let config = client_config(&resolved, "fixture-input");

    // Assert
    assert_eq!(config.min_request_interval, Duration::ZERO);
}

#[test]
fn test_cli_client_config_uses_saltrouter_compat() {
    // Arrange
    let mut resolved = resolved_config(Some("fixture-input"));
    resolved.config.connection.saltrouter_compat = true;

    // Act
    let config = client_config(&resolved, "fixture-input");

    // Assert
    assert!(config.saltrouter_compat);
}

#[test]
fn test_cli_api_mode_maps_legacy() {
    // Act
    let mode = api_mode(Protocol::Legacy);

    // Assert
    assert_eq!(mode, ApiMode::Legacy);
}

#[test]
fn test_cli_api_mode_maps_rest() {
    // Act
    let mode = api_mode(Protocol::Rest);

    // Assert
    assert_eq!(mode, ApiMode::Rest);
}

#[test]
fn test_cli_api_mode_maps_auto() {
    // Act
    let mode = api_mode(Protocol::Auto);

    // Assert
    assert_eq!(mode, ApiMode::Auto);
}

#[test]
fn test_cli_format_from_config_maps_each() {
    // Arrange
    let formats = [
        OutputFormat::Human,
        OutputFormat::Json,
        OutputFormat::Pretty,
        OutputFormat::Jsonl,
        OutputFormat::Tsv,
        OutputFormat::Raw,
    ];

    // Act
    let mapped = formats.map(format_from_config);

    // Assert
    assert_eq!(
        mapped,
        [
            Format::Human,
            Format::Json,
            Format::Pretty,
            Format::Jsonl,
            Format::Tsv,
            Format::Raw,
        ]
    );
}

#[test]
fn test_cli_connection_timeout_uses_config() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let config = sagemcom_config::ConnectionConfig {
        timeout_secs: 12.5,
        ..sagemcom_config::Config::default().connection
    };

    // Act
    let timeout = connection_timeout(&config)?;

    // Assert
    assert_eq!(timeout, Duration::from_millis(12_500));
    Ok(())
}

#[test]
fn test_cli_connection_timeout_unrepresentable_is_configuration_error() {
    // Arrange — 1e300 is finite but beyond `Duration`'s range.
    let config = sagemcom_config::ConnectionConfig {
        timeout_secs: 1e300,
        ..sagemcom_config::Config::default().connection
    };

    // Act
    let result = connection_timeout(&config);

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(8));
    assert!(matches!(result, Err(CliError::Config(_))));
}

#[test]
fn test_cli_no_password_message_names_config_fix() {
    // Act
    let message = NO_PASSWORD;

    // Assert
    assert!(message.contains("sagemcom config set modem.password --stdin"));
    assert!(message.contains("modem.password"));
}

#[test]
fn test_cli_clears_cache_on_authentication_error() {
    // Arrange
    let error = ApiError::Authentication("XMO_AUTHENTICATION_ERR".to_owned());

    // Act
    let clears = clears_cache(&error);

    // Assert
    assert!(clears);
}

#[test]
fn test_cli_clears_cache_on_invalid_session() {
    // Arrange
    let error = ApiError::InvalidSession("XMO_INVALID_SESSION_ERR".to_owned());

    // Act
    let clears = clears_cache(&error);

    // Assert
    assert!(clears);
}

#[test]
fn test_cli_keeps_cache_on_network_error() {
    // Arrange
    let error = ApiError::Connection("refused".to_owned());

    // Act
    let clears = clears_cache(&error);

    // Assert
    assert!(!clears);
}

#[test]
fn test_cli_malformed_certificate_pem_is_usage_error() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange: a PEM block whose body is not a certificate.
    let path = write_temp_pem(
        "malformed",
        b"-----BEGIN CERTIFICATE-----\nnot a certificate\n-----END CERTIFICATE-----\n",
    )?;
    // Act
    let result = build_transport(Some(path.as_path()), false, Duration::from_secs(30));
    remove_temp_pem(&path)?;

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
    Ok(())
}

/// Return the parsed output format for one `--output` value.
fn parsed_output_format(value: &str) -> Option<Format> {
    Cli::try_parse_from(["sagemcom", "get", "Device/X", "--output", value])
        .ok()
        .and_then(|cli| cli.global.output)
}

/// Return the parsed color choice for one `--color` value.
fn parsed_color_choice(value: &str) -> Option<ColorChoice> {
    Cli::try_parse_from(["sagemcom", "get", "Device/X", "--color", value])
        .ok()
        .and_then(|cli| cli.global.color)
}

/// Return every subcommand name in the tree, sorted and with duplicates kept.
fn command_tree_names() -> Vec<String> {
    let root = Cli::command();
    let mut names: Vec<String> = root
        .get_subcommands()
        .flat_map(|subcommand| {
            std::iter::once(subcommand.get_name().to_owned()).chain(
                subcommand
                    .get_subcommands()
                    .map(|child| child.get_name().to_owned()),
            )
        })
        .collect();
    names.sort();
    names
}

#[test]
fn test_cli_format_parses() {
    // Arrange
    let values = ["human", "json", "pretty", "jsonl", "tsv", "raw"];

    // Act
    let formats = values.map(parsed_output_format);

    // Assert
    assert_eq!(
        formats,
        [
            Some(Format::Human),
            Some(Format::Json),
            Some(Format::Pretty),
            Some(Format::Jsonl),
            Some(Format::Tsv),
            Some(Format::Raw),
        ]
    );
}

#[test]
fn test_cli_format_default_is_human() {
    // Arrange
    let format = Format::default();

    // Act
    let name = format
        .to_possible_value()
        .map(|value| value.get_name().to_owned());

    // Assert
    assert_eq!(format, Format::Human);
    assert_eq!(name.as_deref(), Some("human"));
}

#[test]
fn test_cli_format_rejects_unknown() {
    // Arrange
    let argv = ["sagemcom", "get", "Device/X", "--output", "yaml"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_color_choice_parses_each() {
    // Arrange
    let values = ["auto", "always", "never"];

    // Act
    let choices = values.map(parsed_color_choice);

    // Assert
    assert_eq!(
        choices,
        [
            Some(ColorChoice::Auto),
            Some(ColorChoice::Always),
            Some(ColorChoice::Never),
        ]
    );
}

#[test]
fn test_cli_color_choice_default_is_auto() {
    // Arrange
    let choice = ColorChoice::default();

    // Act
    let name = choice
        .to_possible_value()
        .map(|value| value.get_name().to_owned());

    // Assert
    assert_eq!(choice, ColorChoice::Auto);
    assert_eq!(name.as_deref(), Some("auto"));
}

#[test]
fn test_cli_color_choice_rejects_unknown() {
    // Arrange
    let argv = ["sagemcom", "get", "Device/X", "--color", "sometimes"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_color_mode_from_choice_maps_each() {
    // Arrange
    let choices = [ColorChoice::Auto, ColorChoice::Always, ColorChoice::Never];

    // Act
    let mapped = choices.map(color_mode_from_choice);

    // Assert
    assert_eq!(
        mapped,
        [ColorMode::Auto, ColorMode::Always, ColorMode::Never]
    );
}

#[test]
fn test_cli_color_global_flag_before_subcommand_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "--color", "always", "get", "/Device"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.color, Some(ColorChoice::Always));
    assert!(matches!(
        cli.command,
        CliCommand::Get { xpaths } if xpaths == vec!["/Device".to_owned()]
    ));
    Ok(())
}

#[test]
fn test_cli_color_global_flag_after_subcommand_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "get", "/Device", "--color", "never"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.color, Some(ColorChoice::Never));
    Ok(())
}

#[test]
fn test_cli_color_global_flag_omitted_is_none() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "get", "/Device"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.color, None);
    Ok(())
}

#[test]
fn test_cli_output_flag_after_subcommand_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "get", "Device/X", "--output", "json"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.output, Some(Format::Json));
    assert!(matches!(
        cli.command,
        CliCommand::Get { xpaths } if xpaths == vec!["Device/X".to_owned()]
    ));
    Ok(())
}

#[test]
fn test_cli_output_short_flags_parse() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "get",
        "Device/X",
        "-o",
        "tsv",
        "-f",
        "Device.Name",
        "-w",
        "a=1",
        "-w",
        "b=2",
        "-n",
        "5",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.output, Some(Format::Tsv));
    assert_eq!(cli.global.fields.as_deref(), Some("Device.Name"));
    assert_eq!(cli.global.where_, ["a=1".to_owned(), "b=2".to_owned()]);
    assert_eq!(cli.global.limit, Some(5));
    Ok(())
}

#[test]
fn test_cli_write_and_cache_flags_parse() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "--show-secrets",
        "--dry-run",
        "-y",
        "--no-cache",
        "get",
        "Device/X",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(cli.global.show_secrets);
    assert!(cli.global.dry_run);
    assert!(cli.global.yes);
    assert!(cli.global.no_cache);
    Ok(())
}

#[test]
fn test_cli_user_short_flag_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "-u", "ada", "get", "Device/X"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert_eq!(cli.global.user.as_deref(), Some("ada"));
    Ok(())
}

/// Set every name in the clap command tree, groups and leaves alike.
///
/// The list holds one name per registered command, so a repeated name such as
/// `set` appears once for each group that owns it.
const COMMAND_TREE_NAMES: [&str; 105] = [
    "host",
    "wifi",
    "dhcp",
    "portfw",
    "dmz",
    "upnp",
    "firewall",
    "ddns",
    "diag",
    "system",
    // RE9 registers the daemon group, its top-level leaves and its `config` group.
    "daemon",
    "status",
    "check-now",
    "reboot",
    "stop",
    "config",
    "get",
    "tree",
    "describe",
    "commands",
    "paths",
    // RE8.P1 registers the five raw write tools.
    "set",
    "add",
    "delete",
    "rpc",
    "batch",
    "login",
    "logout",
    "status",
    "info",
    "hosts",
    "wan",
    "fiber",
    "lan",
    "dns",
    "time",
    "voice",
    "usb",
    "leds",
    // RE7.P2 registers one or more read leaves in every group.
    "show",
    "show",
    "show",
    "show",
    "show",
    "show",
    "list",
    "list",
    "radios",
    "clients",
    "neighbors",
    "steering",
    "mac-filter",
    "radio-advanced",
    "leases",
    "reservations",
    "arp",
    "speedtest-results",
    "logs",
    "accounts",
    // RE8.P2 registers the group write leaves.
    "rename",
    "set-type",
    "forget",
    "block",
    "unblock",
    "hide",
    "unhide",
    "set",
    "radio-set",
    "wps",
    "scan",
    "reserve",
    "unreserve",
    "set",
    "add",
    "rm",
    "enable",
    "disable",
    "set",
    "off",
    "level",
    "ping",
    "set",
    "on",
    "off",
    "ping",
    // Phase 4A adds the firewall set leaf.
    "set",
    // Phase 4B adds the time set and dns set leaves.
    "set",
    "set",
    "traceroute",
    "nslookup",
    "arping",
    "dhcp-servers",
    "speedtest",
    // RE8.P3 registers the three system write leaves.
    "reboot",
    "factory-reset",
    "password",
    // Phase 5 registers the one configuration group and the daemon reload leaf.
    "config",
    "init",
    "path",
    "list",
    "get",
    "set",
    "migrate",
    "doctor",
    "reload",
];

#[test]
fn test_cli_command_tree_has_no_stub_leaf() {
    // Arrange
    let mut expected = COMMAND_TREE_NAMES.map(str::to_owned).to_vec();
    expected.sort();

    // Act
    let names = command_tree_names();

    // Assert
    assert_eq!(names, expected);
}

/// List the config-key names that a flag id must not reuse.
const CONFIG_KEY_NAMES: [&str; 29] = [
    "host",
    "port",
    "user",
    "password",
    "protocol",
    "timeout_secs",
    "min_request_interval_ms",
    "ca_cert",
    "verify_tls",
    "saltrouter_compat",
    "format",
    "interval_secs",
    "probe_timeout_secs",
    "failure_threshold",
    "reboot_cooldown_secs",
    "max_reboots_per_run",
    "stuck_modem_cooldown_secs",
    "scheduled_reboot_secs",
    "scheduled_reboot_weekday",
    "scheduled_reboot_time",
    "schedule_timezone",
    "interface",
    "require_local_network_grant",
    "sites",
    "socket_path",
    "file",
    "filter",
    "max_bytes",
    "max_files",
];

/// Collect the arguments whose id names a configuration setting.
///
/// Return one `(command path, argument id, has default)` row per distinct id.
fn config_setting_arguments(root: &clap::Command) -> Vec<(String, String, bool)> {
    let mut found: std::collections::BTreeMap<String, (String, bool)> =
        std::collections::BTreeMap::new();
    collect_config_setting_arguments(root, "", &mut found);
    found
        .into_iter()
        .map(|(id, (path, has_default))| (path, id, has_default))
        .collect()
}

/// Walk one command node and record every config-setting argument.
fn collect_config_setting_arguments(
    command: &clap::Command,
    prefix: &str,
    found: &mut std::collections::BTreeMap<String, (String, bool)>,
) {
    let path = format!("{prefix} {}", command.get_name()).trim().to_owned();
    for argument in command.get_arguments() {
        if argument.is_positional() {
            continue;
        }
        let id = argument.get_id().as_str().to_owned();
        if CONFIG_KEY_NAMES.contains(&id.as_str()) {
            let has_default = !argument.get_default_values().is_empty();
            found.insert(id, (path.clone(), has_default));
        }
    }
    for subcommand in command.get_subcommands() {
        collect_config_setting_arguments(subcommand, &path, found);
    }
}

#[test]
fn test_cli_config_setting_flags_are_only_host_user_password() {
    // Arrange
    let root = Cli::command();

    // Act
    let found = config_setting_arguments(&root);
    let ids: Vec<&str> = found
        .iter()
        .map(|(_path, id, _has_default)| id.as_str())
        .collect();
    let with_default: Vec<&(String, String, bool)> = found
        .iter()
        .filter(|(_path, _id, has_default)| *has_default)
        .collect();

    // Assert — a new flag must never shadow a configuration key, and the three
    // surviving overrides must let the file own the default.
    assert_eq!(
        ids,
        vec!["host", "password", "user"],
        "unexpected configuration-setting flags: {found:?}"
    );
    assert_eq!(
        with_default,
        Vec::<&(String, String, bool)>::new(),
        "configuration-setting flags must not carry a default_value: {with_default:?}"
    );
}

/// Build one resolved configuration with the given output format.
fn resolved_with_format(format: Option<Format>) -> ResolvedConfig {
    let mut config = Config::default();
    config.modem.host = "flag-host".to_owned();
    config.modem.user = "flag-user".to_owned();
    config.modem.password = HiddenString::from("fixture-input");
    config.modem.protocol = Protocol::Legacy;
    config.output.format = format.map_or(OutputFormat::Human, |format| match format {
        Format::Human => OutputFormat::Human,
        Format::Json => OutputFormat::Json,
        Format::Pretty => OutputFormat::Pretty,
        Format::Jsonl => OutputFormat::Jsonl,
        Format::Tsv => OutputFormat::Tsv,
        Format::Raw => OutputFormat::Raw,
    });
    config.control.socket_path = "/sagemcom-cli-test-does-not-exist/daemon.sock".to_owned();
    ResolvedConfig {
        config,
        path: PathBuf::from("/tmp/config.toml"),
    }
}

/// Build the default output options.
fn default_options() -> OutputOptions {
    OutputOptions {
        format: Format::Json,
        fields: Vec::new(),
        where_: Vec::new(),
        limit: None,
        show_secrets: false,
        human: HumanRender::default(),
    }
}

#[test]
fn test_cli_output_format_flag_wins_over_config() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let global = GlobalArgs {
        output: Some(Format::Tsv),
        ..GlobalArgs::default()
    };
    let resolved = resolved_with_format(Some(Format::Pretty));

    // Act
    let options = output_options(&global, &resolved, false)?;

    // Assert
    assert_eq!(options.format, Format::Tsv);
    Ok(())
}

#[test]
fn test_cli_output_format_uses_config_when_flag_absent() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let global = GlobalArgs::default();
    let resolved = resolved_with_format(Some(Format::Pretty));

    // Act
    let options = output_options(&global, &resolved, false)?;

    // Assert
    assert_eq!(options.format, Format::Pretty);
    Ok(())
}

#[test]
fn test_cli_output_format_defaults_to_human() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let global = GlobalArgs::default();
    let resolved = resolved_with_format(None);

    // Act
    let options = output_options(&global, &resolved, false)?;

    // Assert
    assert_eq!(options.format, Format::Human);
    Ok(())
}

#[test]
fn test_cli_split_fields_trims() {
    // Arrange
    let fields = Some(" a, b ,c ");

    // Act
    let split = split_fields(fields);

    // Assert
    assert_eq!(split, ["a".to_owned(), "b".to_owned(), "c".to_owned()]);
}

#[test]
fn test_cli_split_fields_absent_is_empty() {
    // Arrange
    let fields = None;

    // Act
    let split = split_fields(fields);

    // Assert
    assert_eq!(split, Vec::<String>::new());
}

#[test]
fn test_cli_split_fields_empty_field_is_kept() {
    // Arrange: the oracle splits and strips, without dropping an empty field.
    let fields = Some("");

    // Act
    let split = split_fields(fields);

    // Assert
    assert_eq!(split, [String::new()]);
}

#[test]
fn test_cli_output_options_carry_filter_limit_and_secrets() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let global = GlobalArgs {
        where_: vec!["a=1".to_owned(), "b!=2".to_owned()],
        limit: Some(3),
        show_secrets: true,
        ..GlobalArgs::default()
    };
    let resolved = resolved_with_format(None);

    // Act
    let options = output_options(&global, &resolved, false)?;

    // Assert
    assert_eq!(options.where_.len(), 2);
    assert_eq!(options.limit, Some(3));
    assert!(options.show_secrets);
    Ok(())
}

#[test]
fn test_cli_output_options_bad_where_is_usage() {
    // Arrange
    let global = GlobalArgs {
        where_: vec!["bad".to_owned()],
        ..GlobalArgs::default()
    };
    let resolved = resolved_with_format(None);

    // Act
    let result = output_options(&global, &resolved, false);

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
}

#[test]
fn test_cli_effective_color_mode_none_uses_config() {
    // Arrange
    let modes = [ColorMode::Auto, ColorMode::Always, ColorMode::Never];

    // Act
    let mapped = modes.map(|mode| effective_color_mode(None, mode));

    // Assert
    assert_eq!(
        mapped,
        [ColorMode::Auto, ColorMode::Always, ColorMode::Never]
    );
}

#[test]
fn test_cli_effective_color_mode_flag_overrides_config() {
    // Arrange
    let cases = [
        (Some(ColorChoice::Never), ColorMode::Always),
        (Some(ColorChoice::Always), ColorMode::Never),
        (Some(ColorChoice::Auto), ColorMode::Always),
    ];

    // Act
    let mapped = cases.map(|(flag, mode)| effective_color_mode(flag, mode));

    // Assert
    assert_eq!(
        mapped,
        [ColorMode::Never, ColorMode::Always, ColorMode::Auto]
    );
}

#[test]
fn test_cli_color_enabled_auto_follows_tty() {
    // Arrange
    let mode = ColorMode::Auto;

    // Act
    let on_tty = color_enabled(mode, true);
    let piped = color_enabled(mode, false);

    // Assert
    assert!(on_tty);
    assert!(!piped);
}

#[test]
fn test_cli_color_enabled_always_and_never_ignore_tty() {
    // Arrange
    let modes = [
        (ColorMode::Always, true),
        (ColorMode::Always, false),
        (ColorMode::Never, true),
        (ColorMode::Never, false),
    ];

    // Act
    let enabled = modes.map(|(mode, is_tty)| color_enabled(mode, is_tty));

    // Assert
    assert_eq!(enabled, [true, true, false, false]);
}

#[test]
fn test_cli_output_options_auto_color_is_off_when_piped() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let global = GlobalArgs::default();
    let resolved = resolved_with_format(None);

    // Act
    let options = output_options(&global, &resolved, false)?;

    // Assert
    assert!(!options.human.color);
    assert_eq!(
        options.human.palette,
        Palette::from_config(&resolved.config.output.colors)
    );
    assert_eq!(options.human.view, HumanView::Generic);
    Ok(())
}

#[test]
fn test_cli_output_options_auto_color_is_on_when_tty() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let global = GlobalArgs::default();
    let resolved = resolved_with_format(None);

    // Act
    let options = output_options(&global, &resolved, true)?;

    // Assert
    assert!(options.human.color);
    Ok(())
}

#[test]
fn test_cli_output_options_config_always_colors_piped_output()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let global = GlobalArgs::default();
    let mut resolved = resolved_with_format(None);
    resolved.config.output.color = ColorMode::Always;

    // Act
    let options = output_options(&global, &resolved, false)?;

    // Assert
    assert!(options.human.color);
    Ok(())
}

#[test]
fn test_cli_output_options_flag_always_overrides_config_never()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let global = GlobalArgs {
        color: Some(ColorChoice::Always),
        ..GlobalArgs::default()
    };
    let mut resolved = resolved_with_format(None);
    resolved.config.output.color = ColorMode::Never;

    // Act
    let options = output_options(&global, &resolved, false)?;

    // Assert
    assert!(options.human.color);
    Ok(())
}

#[test]
fn test_cli_output_options_flag_never_overrides_config_always_on_tty()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let global = GlobalArgs {
        color: Some(ColorChoice::Never),
        ..GlobalArgs::default()
    };
    let mut resolved = resolved_with_format(None);
    resolved.config.output.color = ColorMode::Always;

    // Act
    let options = output_options(&global, &resolved, true)?;

    // Assert
    assert!(!options.human.color);
    Ok(())
}

#[test]
fn test_cli_output_options_palette_uses_configured_colors() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let global = GlobalArgs::default();
    let mut resolved = resolved_with_format(None);
    let colors = ColorsConfig {
        heading: ColorName::Red,
        string: ColorName::BrightCyan,
        ..Default::default()
    };
    resolved.config.output.colors = colors.clone();

    // Act
    let options = output_options(&global, &resolved, false)?;

    // Assert
    assert_eq!(options.human.palette, Palette::from_config(&colors));
    Ok(())
}

#[test]
fn test_cli_human_view_from_command_commands_is_commands() {
    // Arrange
    let command = CliCommand::Commands;

    // Act
    let view = HumanView::from_command(&command);

    // Assert
    assert_eq!(view, HumanView::Commands);
}

#[test]
fn test_cli_piped_auto_human_output_has_no_ansi() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let global = GlobalArgs::default();
    let resolved = resolved_with_format(Some(Format::Human));
    let options = output_options(&global, &resolved, false)?;

    // Act
    let text = output::emit(&json!({"ok": true, "count": 2}), &options)?;

    // Assert
    assert_eq!(text, "ok:    true\ncount: 2\n");
    assert!(!text.contains('\u{1b}'));
    Ok(())
}

#[test]
fn test_cli_piped_always_human_output_has_ansi() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let global = GlobalArgs {
        color: Some(ColorChoice::Always),
        ..GlobalArgs::default()
    };
    let resolved = resolved_with_format(Some(Format::Human));
    let options = output_options(&global, &resolved, false)?;

    // Act
    let text = output::emit(&json!({"ok": true}), &options)?;

    // Assert
    assert_eq!(text, "\x1b[94mok\x1b[0m: \x1b[92mtrue\x1b[0m\n");
    Ok(())
}

#[test]
fn test_cli_login_payload_renders_expected_bytes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let value = json!({
        "ok": true,
        "host": "http://127.0.0.1:9",
        "user": "admin",
        "session_id": 12345,
    });

    // Act
    let text = output::emit(&value, &default_options())?;

    // Assert
    assert_eq!(
        text,
        "{\"ok\":true,\"host\":\"http://127.0.0.1:9\",\"user\":\"admin\",\"session_id\":12345}\n"
    );
    Ok(())
}

#[test]
fn test_cli_logout_payload_renders_expected_bytes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let value = json!({"ok": true});

    // Act
    let output = finish(&value, Vec::new(), &default_options())?;

    // Assert
    assert_eq!(output.text, "{\"ok\":true}\n");
    assert_eq!(output.warnings, Vec::<String>::new());
    Ok(())
}

#[test]
fn test_cli_finish_carries_the_cache_warning() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let value = json!({"ok": true});
    let warning = vec!["session cache disabled: test".to_owned()];

    // Act
    let output = finish(&value, warning, &default_options())?;

    // Assert
    assert_eq!(output.warnings, ["session cache disabled: test".to_owned()]);
    assert_eq!(output.text, "{\"ok\":true}\n");
    Ok(())
}

#[tokio::test]
async fn test_cli_run_bad_where_is_usage() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = write_scoped_config(dir.path(), "file-host", "file-user")?;
    let cli = Cli {
        global: GlobalArgs {
            config: Some(path),
            where_: vec!["bad".to_owned()],
            ..GlobalArgs::default()
        },
        command: CliCommand::Get {
            xpaths: vec!["Device/X".to_owned()],
        },
    };

    // Act
    let result = run(cli).await;

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(2));
    assert!(matches!(result, Err(CliError::Usage(_))));
    Ok(())
}

#[tokio::test]
async fn test_cli_run_unreadable_config_is_configuration_error() {
    // Arrange
    let cli = Cli {
        global: GlobalArgs {
            config: Some(std::env::temp_dir()),
            ..GlobalArgs::default()
        },
        command: CliCommand::Get {
            xpaths: vec!["Device/X".to_owned()],
        },
    };

    // Act
    let result = run(cli).await;

    // Assert
    assert_eq!(result.as_ref().err().map(CliError::exit_code), Some(8));
    assert!(matches!(result, Err(CliError::Config(_))));
}

#[test]
fn test_not_found_message() {
    // Arrange
    let error = CliError::NotFound {
        what: "wifi network".to_owned(),
        ident: "guest".to_owned(),
    };

    // Act
    let message = error.to_string();

    // Assert
    assert_eq!(message, "no wifi network matching 'guest'");
}

#[test]
fn test_confirmation_message_is_as_is() {
    // Arrange
    let error = CliError::Confirmation {
        message: "this action is destructive; re-run with --yes".to_owned(),
        actions: Some(json!([{"method": "deleteChild"}])),
    };

    // Act
    let message = error.to_string();

    // Assert
    assert_eq!(message, "this action is destructive; re-run with --yes");
}

#[test]
fn test_cli_status_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "status"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Status));
    Ok(())
}

#[test]
fn test_cli_info_processes_flag_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "info", "--processes"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Info { processes: true }));
    Ok(())
}

#[test]
fn test_cli_info_defaults_without_processes() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "info"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Info { processes: false }));
    Ok(())
}

#[test]
fn test_cli_hosts_flags_parse() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "hosts", "-a", "--raw"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Hosts {
            all: true,
            raw: true
        }
    ));
    Ok(())
}

#[test]
fn test_cli_hosts_defaults_to_active_compact() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "hosts"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Hosts {
            all: false,
            raw: false
        }
    ));
    Ok(())
}

#[test]
fn test_cli_wan_raw_flag_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wan", "--raw"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Wan { raw: true }));
    Ok(())
}

#[test]
fn test_cli_wan_defaults_to_summary() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wan"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Wan { raw: false }));
    Ok(())
}

#[test]
fn test_cli_fiber_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "fiber"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Fiber));
    Ok(())
}

#[test]
fn test_cli_lan_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "lan"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Lan));
    Ok(())
}

#[test]
fn test_cli_dns_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "dns"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Dns { command: None }));
    Ok(())
}

#[test]
fn test_cli_time_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "time"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Time { command: None }));
    Ok(())
}

#[test]
fn test_cli_voice_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "voice"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Voice));
    Ok(())
}

#[test]
fn test_cli_usb_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "usb"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Usb));
    Ok(())
}

#[test]
fn test_cli_leds_read_form_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "leds"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(cli.command, CliCommand::Leds { mode: None }));
    Ok(())
}

#[test]
fn test_cli_leds_on_parses_the_write_mode() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "leds", "on"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Leds {
            mode: Some(LedsMode::On)
        }
    ));
    Ok(())
}

#[test]
fn test_cli_leds_off_parses_the_write_mode() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "leds", "off"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Leds {
            mode: Some(LedsMode::Off)
        }
    ));
    Ok(())
}

#[test]
fn test_cli_leds_rejects_an_unknown_mode() {
    // Arrange
    let argv = ["sagemcom", "leds", "blink"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_host_show_parses_the_identifier() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "host", "show", "laptop"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Host {
            command: HostCommand::Show { ident }
        } if ident == "laptop"
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_list_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wifi", "list"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::List
        }
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_show_parses_the_identifier() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wifi", "show", "PRIV1"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::Show { ident }
        } if ident == "PRIV1"
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_radios_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wifi", "radios"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::Radios
        }
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_clients_all_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wifi", "clients", "-a"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::Clients { all: true }
        }
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_neighbors_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wifi", "neighbors"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::Neighbors
        }
    ));
    Ok(())
}

#[test]
fn test_cli_dhcp_leases_all_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "dhcp", "leases", "-a"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Dhcp {
            command: DhcpCommand::Leases { all: true }
        }
    ));
    Ok(())
}

#[test]
fn test_cli_dhcp_reservations_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "dhcp", "reservations"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Dhcp {
            command: DhcpCommand::Reservations
        }
    ));
    Ok(())
}

#[test]
fn test_cli_portfw_list_all_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "portfw", "list", "-a"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Portfw {
            command: PortfwCommand::List { all: true }
        }
    ));
    Ok(())
}

#[test]
fn test_cli_dmz_show_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "dmz", "show"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Dmz {
            command: DmzCommand::Show
        }
    ));
    Ok(())
}

#[test]
fn test_cli_upnp_show_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "upnp", "show"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Upnp {
            command: UpnpCommand::Show
        }
    ));
    Ok(())
}

#[test]
fn test_cli_firewall_show_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "firewall", "show"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Firewall {
            command: FirewallCommand::Show
        }
    ));
    Ok(())
}

#[test]
fn test_cli_ddns_show_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "ddns", "show"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Ddns {
            command: DdnsCommand::Show
        }
    ));
    Ok(())
}

#[test]
fn test_cli_diag_arp_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "diag", "arp"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Diag {
            command: DiagCommand::Arp
        }
    ));
    Ok(())
}

#[test]
fn test_cli_diag_speedtest_results_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "diag", "speedtest-results"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Diag {
            command: DiagCommand::SpeedtestResults
        }
    ));
    Ok(())
}

#[test]
fn test_cli_system_logs_parses_save_and_tail() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom", "system", "logs", "--save", "out.log", "--tail", "3",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::System {
            command: SystemCommand::Logs {
                save: Some(path),
                tail: Some(3),
            }
        } if path == Path::new("out.log")
    ));
    Ok(())
}

#[test]
fn test_cli_system_accounts_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "system", "accounts"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::System {
            command: SystemCommand::Accounts
        }
    ));
    Ok(())
}

#[test]
fn test_cli_system_reboot_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "system", "reboot"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::System {
            command: SystemCommand::Reboot
        }
    ));
    Ok(())
}

#[test]
fn test_cli_system_factory_reset_parses_mode() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "system", "factory-reset", "--mode", "Services"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::System {
            command: SystemCommand::FactoryReset { mode: Some(mode) }
        } if mode == "Services"
    ));
    Ok(())
}

#[test]
fn test_cli_system_password_takes_new_and_optional_old() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom", "system", "password", "--old", "oldpass", "--new", "newpass",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::System {
            command: SystemCommand::Password {
                old: Some(old),
                new,
            }
        } if old.expose() == "oldpass" && new.expose() == "newpass"
    ));
    Ok(())
}

#[test]
fn test_cli_system_password_requires_new() {
    // Arrange
    let argv = ["sagemcom", "system", "password"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_flag_pair_both_absent_is_none() {
    // Arrange — the Click pair defaults to None (`cli.py:734-737`).
    let (on, off) = (false, false);

    // Act
    let state = flag_pair(on, off);

    // Assert
    assert_eq!(state, None);
}

#[test]
fn test_cli_flag_pair_on_is_some_true() {
    // Arrange
    let (on, off) = (true, false);

    // Act
    let state = flag_pair(on, off);

    // Assert
    assert_eq!(state, Some(true));
}

#[test]
fn test_cli_flag_pair_off_is_some_false() {
    // Arrange
    let (on, off) = (false, true);

    // Act
    let state = flag_pair(on, off);

    // Assert
    assert_eq!(state, Some(false));
}

#[test]
fn test_cli_flag_pair_both_set_is_none() {
    // Arrange — clap rejects this pair before the helper runs.
    let (on, off) = (true, true);

    // Act
    let state = flag_pair(on, off);

    // Assert
    assert_eq!(state, None);
}

#[test]
fn test_cli_parse_firewall_level_upper_cases_the_word() {
    // Arrange
    let raw = "medium";

    // Act
    let level = parse_firewall_level(raw).ok();

    // Assert
    assert_eq!(level, Some("MEDIUM".to_owned()));
}

#[test]
fn test_cli_parse_firewall_level_keeps_advanced() {
    // Arrange — the oracle keeps the mixed-case spelling (`cli.py:1315`).
    let raw = "Advanced";

    // Act
    let level = parse_firewall_level(raw).ok();

    // Assert
    assert_eq!(level, Some("Advanced".to_owned()));
}

#[test]
fn test_cli_parse_firewall_level_rejects_an_unknown_level() {
    // Arrange
    let raw = "paranoid";

    // Act
    let error = parse_firewall_level(raw).err();

    // Assert
    assert_eq!(error, Some("invalid firewall level: paranoid".to_owned()));
}

#[test]
fn test_cli_parse_proto_upper_cases_the_word() {
    // Arrange
    let raw = "udp";

    // Act
    let proto = parse_proto(raw).ok();

    // Assert
    assert_eq!(proto, Some("UDP".to_owned()));
}

#[test]
fn test_cli_parse_proto_rejects_an_unknown_word() {
    // Arrange
    let raw = "sctp";

    // Act
    let error = parse_proto(raw).err();

    // Assert
    assert_eq!(error, Some("invalid protocol: sctp".to_owned()));
}

#[test]
fn test_cli_host_rename_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "host", "rename", "laptop", "desk"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Host {
            command: HostCommand::Rename { ident, name }
        } if ident == "laptop" && name == "desk"
    ));
    Ok(())
}

#[test]
fn test_cli_host_set_type_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "host", "set-type", "laptop", "TV"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Host {
            command: HostCommand::SetType { ident, device_type }
        } if ident == "laptop" && device_type == "TV"
    ));
    Ok(())
}

#[test]
fn test_cli_host_forget_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "host", "forget", "1"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Host {
            command: HostCommand::Forget { ident }
        } if ident == "1"
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_set_parses_the_flag_pairs() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the tri-state flags mirror Click's `--enable/--disable`.
    let argv = [
        "sagemcom",
        "wifi",
        "set",
        "WL_PRIV_5G",
        "--ssid",
        "home",
        "--password",
        "secret",
        "--security",
        "wpa2_personal",
        "--enable",
        "--visible",
        "--isolation",
        "--no-wps",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::Set {
                ident,
                ssid,
                password,
                security,
                enable: true,
                disable: false,
                hidden: false,
                visible: true,
                isolation: true,
                no_isolation: false,
                wps: false,
                no_wps: true,
                ..
            }
        } if ident == "WL_PRIV_5G"
            && ssid.as_deref() == Some("home")
            && password.as_ref().map(HiddenValue::expose) == Some("secret")
            && security.as_deref() == Some("wpa2_personal")
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_set_rejects_a_conflicting_pair() {
    // Arrange
    let argv = ["sagemcom", "wifi", "set", "PRIV1", "--enable", "--disable"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_wifi_radio_set_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "wifi",
        "radio-set",
        "RADIO5G",
        "--channel",
        "36",
        "--bandwidth",
        "80mhz",
        "--enable",
        "--power",
        "-1",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::RadioSet {
                radio,
                channel,
                bandwidth,
                enable: true,
                disable: false,
                power: Some(-1),
                ..
            }
        } if radio == "RADIO5G"
            && channel.as_deref() == Some("36")
            && bandwidth.as_deref() == Some("80mhz")
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_wps_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wifi", "wps", "PRIV1"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::Wps { ident }
        } if ident == "PRIV1"
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_scan_defaults_to_radio2g4() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the oracle defaults the radio (`cli.py:862`).
    let argv = ["sagemcom", "wifi", "scan"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::Scan { radio }
        } if radio == "RADIO2G4"
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_scan_parses_the_radio() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wifi", "scan", "RADIO5G"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::Scan { radio }
        } if radio == "RADIO5G"
    ));
    Ok(())
}

#[test]
fn test_cli_dhcp_reserve_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "dhcp",
        "reserve",
        "AA:BB:CC:00:00:01",
        "192.0.2.50",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Dhcp {
            command: DhcpCommand::Reserve { mac, ip }
        } if mac == "AA:BB:CC:00:00:01" && ip == "192.0.2.50"
    ));
    Ok(())
}

#[test]
fn test_cli_dhcp_unreserve_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "dhcp", "unreserve", "RES_1"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Dhcp {
            command: DhcpCommand::Unreserve { ident }
        } if ident == "RES_1"
    ));
    Ok(())
}

#[test]
fn test_cli_dhcp_set_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "dhcp",
        "set",
        "--disable",
        "--start",
        "192.0.2.100",
        "--end",
        "192.0.2.200",
        "--lease-time",
        "3600",
        "--dns",
        "192.0.2.53",
        "--domain",
        "example.test",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Dhcp {
            command: DhcpCommand::Set {
                enable: false,
                disable: true,
                start: Some(ref start),
                end: Some(ref end),
                lease_time: Some(3600),
                dns: Some(ref dns),
                domain: Some(ref domain),
            }
        } if start == "192.0.2.100"
            && end == "192.0.2.200"
            && dns == "192.0.2.53"
            && domain == "example.test"
    ));
    Ok(())
}

#[test]
fn test_cli_portfw_add_parses_and_uppercases_the_proto() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "portfw",
        "add",
        "--ip",
        "192.0.2.10",
        "--ext-port",
        "5000-5010",
        "--int-port",
        "8080",
        "--proto",
        "tcp",
        "--desc",
        "web",
        "--remote-host",
        "203.0.113.9",
        "--disabled",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Portfw {
            command: PortfwCommand::Add {
                ip,
                ext_port,
                int_port: Some(8080),
                proto,
                desc,
                remote_host,
                disabled: true,
            }
        } if ip == "192.0.2.10"
            && ext_port == "5000-5010"
            && proto == "TCP"
            && desc == "web"
            && remote_host == "203.0.113.9"
    ));
    Ok(())
}

#[test]
fn test_cli_portfw_add_rejects_an_unknown_proto() {
    // Arrange
    let argv = [
        "sagemcom",
        "portfw",
        "add",
        "--ip",
        "192.0.2.10",
        "--ext-port",
        "443",
        "--proto",
        "sctp",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_portfw_rm_parses_the_uids() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "portfw", "rm", "1", "2"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Portfw {
            command: PortfwCommand::Rm { uids }
        } if uids == [1, 2]
    ));
    Ok(())
}

#[test]
fn test_cli_portfw_enable_parses_the_uids() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "portfw", "enable", "3"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Portfw {
            command: PortfwCommand::Enable { uids }
        } if uids == [3]
    ));
    Ok(())
}

#[test]
fn test_cli_portfw_disable_parses_the_uids() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "portfw", "disable", "4", "5"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Portfw {
            command: PortfwCommand::Disable { uids }
        } if uids == [4, 5]
    ));
    Ok(())
}

#[test]
fn test_cli_dmz_set_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "dmz", "set", "laptop"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Dmz {
            command: DmzCommand::Set { target }
        } if target == "laptop"
    ));
    Ok(())
}

#[test]
fn test_cli_dmz_off_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "dmz", "off"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Dmz {
            command: DmzCommand::Off
        }
    ));
    Ok(())
}

#[test]
fn test_cli_firewall_level_canonicalises_advanced() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "firewall", "level", "advanced"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Firewall {
            command: FirewallCommand::Level { level }
        } if level == "Advanced"
    ));
    Ok(())
}

#[test]
fn test_cli_firewall_level_rejects_an_unknown_level() {
    // Arrange
    let argv = ["sagemcom", "firewall", "level", "paranoid"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_firewall_ping_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "firewall",
        "ping",
        "on",
        "--iface",
        "IP_BR_LAN",
        "--v6",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Firewall {
            command: FirewallCommand::Ping { state, iface, v6: true }
        } if state == "on" && iface == "IP_BR_LAN"
    ));
    Ok(())
}

#[test]
fn test_cli_ddns_set_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "ddns",
        "set",
        "--enable",
        "--service",
        "dyndns",
        "--username",
        "user",
        "--password",
        "secret",
        "--hostname",
        "home.example",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Ddns {
            command: DdnsCommand::Set {
                enable: true,
                disable: false,
                service: Some(ref service),
                username: Some(ref username),
                password: Some(ref password),
                hostname: Some(ref hostname),
                ..
            }
        } if service == "dyndns"
            && username == "user"
            && password.expose() == "secret"
            && hostname == "home.example"
    ));
    Ok(())
}

#[test]
fn test_cli_upnp_on_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "upnp", "on"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Upnp {
            command: UpnpCommand::On
        }
    ));
    Ok(())
}

#[test]
fn test_cli_upnp_off_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "upnp", "off"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Upnp {
            command: UpnpCommand::Off
        }
    ));
    Ok(())
}

#[test]
fn test_cli_diag_ping_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "diag",
        "ping",
        "example.com",
        "-c",
        "2",
        "--iface",
        "IP_BR_LAN",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Diag {
            command: DiagCommand::Ping { host, count: 2, iface }
        } if host == "example.com" && iface == "IP_BR_LAN"
    ));
    Ok(())
}

#[test]
fn test_cli_diag_traceroute_defaults_the_count() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "diag", "traceroute", "example.com"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Diag {
            command: DiagCommand::Traceroute { host, count: 3, iface }
        } if host == "example.com" && iface == "IP_DATA"
    ));
    Ok(())
}

#[test]
fn test_cli_diag_nslookup_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "diag", "nslookup", "example.com"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Diag {
            command: DiagCommand::Nslookup { host }
        } if host == "example.com"
    ));
    Ok(())
}

#[test]
fn test_cli_diag_arping_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "diag", "arping"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Diag {
            command: DiagCommand::Arping
        }
    ));
    Ok(())
}

#[test]
fn test_cli_diag_dhcp_servers_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "diag", "dhcp-servers"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Diag {
            command: DiagCommand::DhcpServers
        }
    ));
    Ok(())
}

#[test]
fn test_hidden_value_debug_is_redacted() {
    // Arrange
    let value = HiddenValue::from("clear-secret");

    // Act
    let debug = format!("{value:?}");

    // Assert
    assert_eq!(debug, "<redacted>");
}

#[test]
fn test_cli_diag_speedtest_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "diag", "speedtest", "--servers"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Diag {
            command: DiagCommand::Speedtest { servers: true }
        }
    ));
    Ok(())
}

// -------------------------------------------- additional modem controls (Phase 4A)

#[test]
fn test_cli_wifi_steering_show_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wifi", "steering", "show"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::Steering {
                command: SteeringCommand::Show
            }
        }
    ));
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one clap parse test covers every new steering flag"
)]
fn test_cli_wifi_steering_set_parses_every_flag() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "wifi",
        "steering",
        "set",
        "--disable",
        "--bsd-scheme",
        "2",
        "--bss-transition",
        "off",
        "--legacy-band-steering",
        "on",
        "--bounce-window",
        "180",
        "--bounce-counts",
        "2",
        "--bounce-dwell",
        "1800",
        "--phy-rate",
        "0",
        "--slowest-link-airtime",
        "0",
        "--debug",
        "on",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::Steering {
                command: SteeringCommand::Set {
                    enable: false,
                    disable: true,
                    bsd_scheme,
                    bss_transition,
                    legacy_band_steering,
                    bounce_window,
                    bounce_counts,
                    bounce_dwell,
                    phy_rate,
                    slowest_link_airtime,
                    debug,
                }
            }
        } if bsd_scheme.as_deref() == Some("2")
            && bss_transition.as_deref() == Some("off")
            && legacy_band_steering.as_deref() == Some("on")
            && bounce_window.as_deref() == Some("180")
            && bounce_counts.as_deref() == Some("2")
            && bounce_dwell.as_deref() == Some("1800")
            && phy_rate.as_deref() == Some("0")
            && slowest_link_airtime.as_deref() == Some("0")
            && debug.as_deref() == Some("on")
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_steering_set_conflicting_pair_is_usage_error() {
    // Arrange
    let argv = [
        "sagemcom",
        "wifi",
        "steering",
        "set",
        "--enable",
        "--disable",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_wifi_steering_set_rejects_unknown_toggle() {
    // Arrange
    let argv = [
        "sagemcom",
        "wifi",
        "steering",
        "set",
        "--bss-transition",
        "maybe",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_wifi_steering_help_notes_status_and_no_reboot() {
    // Arrange
    let argv = ["sagemcom", "wifi", "steering", "show", "--help"];

    // Act
    let error = Cli::try_parse_from(argv).err();
    let help = error.map(|error| error.to_string()).unwrap_or_default();

    // Assert
    assert!(help.contains("status"));
    assert!(help.contains("reboot"));
}

#[test]
fn test_cli_wifi_set_ap_extra_flags_parse() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "wifi",
        "set",
        "WL_PRIV_5G",
        "--wmm",
        "off",
        "--uapsd",
        "on",
        "--direct-multicast",
        "off",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::Set {
                wmm,
                uapsd,
                direct_multicast,
                ..
            }
        } if wmm.as_deref() == Some("off")
            && uapsd.as_deref() == Some("on")
            && direct_multicast.as_deref() == Some("off")
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_show_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wifi", "mac-filter", "show", "PRIV1"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::MacFilter {
                command: MacFilterCommand::Show { ap }
            }
        } if ap == "PRIV1"
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_set_parses_add_remove_and_mode()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "wifi",
        "mac-filter",
        "set",
        "PRIV1",
        "--mode",
        "blacklist",
        "--add",
        "aa:bb:cc:00:00:01",
        "aa:bb:cc:00:00:02",
        "--remove",
        "aa-bb-cc-00-00-03",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::MacFilter {
                command: MacFilterCommand::Set {
                    ap,
                    mode,
                    add,
                    remove,
                    clear: false,
                }
            }
        } if ap == "PRIV1"
            && mode.as_deref() == Some("blacklist")
            && add == vec!["aa:bb:cc:00:00:01", "aa:bb:cc:00:00:02"]
            && remove == vec!["aa-bb-cc-00-00-03"]
    ));
    Ok(())
}

#[test]
fn test_cli_wifi_mac_filter_set_clear_conflicts_with_add() {
    // Arrange
    let argv = [
        "sagemcom",
        "wifi",
        "mac-filter",
        "set",
        "PRIV1",
        "--clear",
        "--add",
        "aa:bb:cc:00:00:01",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_wifi_mac_filter_set_clear_conflicts_with_remove() {
    // Arrange
    let argv = [
        "sagemcom",
        "wifi",
        "mac-filter",
        "set",
        "PRIV1",
        "--clear",
        "--remove",
        "aa:bb:cc:00:00:01",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_wifi_radio_advanced_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "wifi", "radio-advanced", "RADIO5G"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::RadioAdvanced { radio }
        } if radio == "RADIO5G"
    ));
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one clap parse test covers every new radio-set flag"
)]
fn test_cli_wifi_radio_set_advanced_flags_parse() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "wifi",
        "radio-set",
        "RADIO2G4",
        "--auto-channel-refresh",
        "900",
        "--extension-channel",
        "above",
        "--guard-interval",
        "400nsec",
        "--beacon-period",
        "100",
        "--dtim-period",
        "1",
        "--frag-threshold",
        "2346",
        "--rts-threshold",
        "2347",
        "--retry-limit",
        "7",
        "--long-retry-limit",
        "6",
        "--preamble",
        "short",
        "--packet-aggregation",
        "on",
        "--mcs",
        "-1",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Wifi {
            command: WifiCommand::RadioSet {
                radio,
                auto_channel_refresh,
                extension_channel,
                guard_interval,
                beacon_period,
                dtim_period,
                frag_threshold,
                rts_threshold,
                retry_limit,
                long_retry_limit,
                preamble,
                packet_aggregation,
                mcs,
                ..
            }
        } if radio == "RADIO2G4"
            && auto_channel_refresh.as_deref() == Some("900")
            && extension_channel.as_deref() == Some("above")
            && guard_interval.as_deref() == Some("400nsec")
            && beacon_period.as_deref() == Some("100")
            && dtim_period.as_deref() == Some("1")
            && frag_threshold.as_deref() == Some("2346")
            && rts_threshold.as_deref() == Some("2347")
            && retry_limit.as_deref() == Some("7")
            && long_retry_limit.as_deref() == Some("6")
            && preamble.as_deref() == Some("short")
            && packet_aggregation.as_deref() == Some("on")
            && mcs.as_deref() == Some("-1")
    ));
    Ok(())
}

#[test]
fn test_cli_host_block_parses_hours() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "host", "block", "laptop", "--hours", "4"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Host {
            command: HostCommand::Block { ident, hours }
        } if ident == "laptop" && hours == "4"
    ));
    Ok(())
}

#[test]
fn test_cli_host_block_negative_hours_parses_for_validation()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "host", "block", "laptop", "--hours", "-1"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Host {
            command: HostCommand::Block { hours, .. }
        } if hours == "-1"
    ));
    Ok(())
}

#[test]
fn test_cli_host_block_requires_hours() {
    // Arrange
    let argv = ["sagemcom", "host", "block", "laptop"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_host_unblock_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "host", "unblock", "laptop"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Host {
            command: HostCommand::Unblock { ident }
        } if ident == "laptop"
    ));
    Ok(())
}

#[test]
fn test_cli_host_hide_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "host", "hide", "laptop"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Host {
            command: HostCommand::Hide { ident }
        } if ident == "laptop"
    ));
    Ok(())
}

#[test]
fn test_cli_host_unhide_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "host", "unhide", "laptop"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Host {
            command: HostCommand::Unhide { ident }
        } if ident == "laptop"
    ));
    Ok(())
}

#[test]
fn test_cli_host_help_names_the_written_leaf() {
    // Arrange
    let argv = ["sagemcom", "host", "block", "--help"];

    // Act
    let error = Cli::try_parse_from(argv).err();
    let help = error.map(|error| error.to_string()).unwrap_or_default();

    // Assert
    assert!(help.contains("UnblockHoursCount"));
}

#[test]
fn test_cli_firewall_set_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "firewall",
        "set",
        "--port-scan-detection",
        "on",
        "--block-fragmented",
        "off",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Firewall {
            command: FirewallCommand::Set {
                port_scan_detection,
                block_fragmented,
            }
        } if port_scan_detection.as_deref() == Some("on")
            && block_fragmented.as_deref() == Some("off")
    ));
    Ok(())
}

#[test]
fn test_cli_firewall_set_rejects_unknown_toggle() {
    // Arrange
    let argv = [
        "sagemcom",
        "firewall",
        "set",
        "--port-scan-detection",
        "maybe",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

// -------------------------------------------- time and DNS controls (Phase 4B)

#[test]
fn test_cli_time_set_parses_every_flag() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "time",
        "set",
        "--disable",
        "--server",
        "1",
        "pool.example",
        "--server",
        "2",
        "ntp.example",
        "--timezone",
        "EST5EDT,M3.2.0,M11.1.0",
        "--sync-interval",
        "24",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Time {
            command: Some(TimeCommand::Set {
                enable: false,
                disable: true,
                server,
                timezone,
                sync_interval,
            })
        } if server
            == vec![
                "1".to_owned(),
                "pool.example".to_owned(),
                "2".to_owned(),
                "ntp.example".to_owned(),
            ]
            && timezone.as_deref() == Some("EST5EDT,M3.2.0,M11.1.0")
            && sync_interval.as_deref() == Some("24")
    ));
    Ok(())
}

#[test]
fn test_cli_time_set_enable_disable_conflict() {
    // Arrange
    let argv = ["sagemcom", "time", "set", "--enable", "--disable"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_time_set_server_requires_host() {
    // Arrange
    let argv = ["sagemcom", "time", "set", "--server", "1"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_time_help_names_the_written_leaves() {
    // Arrange
    let argv = ["sagemcom", "time", "set", "--help"];

    // Act
    let error = Cli::try_parse_from(argv).err();
    let help = error.map(|error| error.to_string()).unwrap_or_default();

    // Assert
    assert!(help.contains("Device/Time/Enable"));
    assert!(help.contains("NTPServer"));
    assert!(help.contains("LocalTimeZone"));
    assert!(help.contains("NTPSyncInterval"));
}

#[test]
fn test_cli_dns_set_parses_every_flag() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = [
        "sagemcom",
        "dns",
        "set",
        "--relay-enable",
        "--client-disable",
        "--cache-size",
        "150",
        "--forward-uid",
        "1",
        "--forward-server",
        "9.9.9.9",
        "--forward-enable",
    ];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Dns {
            command: Some(DnsCommand::Set {
                relay_enable: true,
                relay_disable: false,
                client_enable: false,
                client_disable: true,
                cache_size,
                forward_uid,
                forward_server,
                forward_enable: true,
                forward_disable: false,
                forward_remove: None,
            })
        } if cache_size.as_deref() == Some("150")
            && forward_uid.as_deref() == Some("1")
            && forward_server.as_deref() == Some("9.9.9.9")
    ));
    Ok(())
}

#[test]
fn test_cli_dns_set_forward_remove_parses() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let argv = ["sagemcom", "dns", "set", "--forward-remove", "2"];

    // Act
    let cli = Cli::try_parse_from(argv)?;

    // Assert
    assert!(matches!(
        cli.command,
        CliCommand::Dns {
            command: Some(DnsCommand::Set {
                forward_remove: Some(uid),
                forward_uid: None,
                ..
            })
        } if uid == "2"
    ));
    Ok(())
}

#[test]
fn test_cli_dns_set_relay_pair_conflict_is_usage_error() {
    // Arrange
    let argv = [
        "sagemcom",
        "dns",
        "set",
        "--relay-enable",
        "--relay-disable",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_dns_set_client_pair_conflict_is_usage_error() {
    // Arrange
    let argv = [
        "sagemcom",
        "dns",
        "set",
        "--client-enable",
        "--client-disable",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_dns_set_forward_pair_conflict_is_usage_error() {
    // Arrange
    let argv = [
        "sagemcom",
        "dns",
        "set",
        "--forward-uid",
        "1",
        "--forward-enable",
        "--forward-disable",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_dns_set_forward_server_requires_uid() {
    // Arrange
    let argv = ["sagemcom", "dns", "set", "--forward-server", "9.9.9.9"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_dns_set_forward_remove_conflicts_with_uid() {
    // Arrange
    let argv = [
        "sagemcom",
        "dns",
        "set",
        "--forward-remove",
        "1",
        "--forward-uid",
        "2",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_dns_set_forward_enable_requires_uid() {
    // Arrange
    let argv = ["sagemcom", "dns", "set", "--forward-enable"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_dns_set_forward_disable_requires_uid() {
    // Arrange
    let argv = ["sagemcom", "dns", "set", "--forward-disable"];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_dns_set_forward_remove_conflicts_with_server() {
    // Arrange
    let argv = [
        "sagemcom",
        "dns",
        "set",
        "--forward-remove",
        "1",
        "--forward-server",
        "9.9.9.9",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_dns_set_forward_remove_conflicts_with_enable() {
    // Arrange
    let argv = [
        "sagemcom",
        "dns",
        "set",
        "--forward-remove",
        "1",
        "--forward-enable",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_dns_set_forward_remove_conflicts_with_disable() {
    // Arrange
    let argv = [
        "sagemcom",
        "dns",
        "set",
        "--forward-remove",
        "1",
        "--forward-disable",
    ];

    // Act
    let error = Cli::try_parse_from(argv).err();

    // Assert
    assert_eq!(error.map(|error| error.exit_code()), Some(2));
}

#[test]
fn test_cli_dns_set_help_names_resolver_leaves_and_dhcp_distinction() {
    // Arrange
    let argv = ["sagemcom", "dns", "set", "--help"];

    // Act
    let error = Cli::try_parse_from(argv).err();
    let help = error.map(|error| error.to_string()).unwrap_or_default();

    // Assert
    assert!(help.contains("Device/DNS/Relay/Enable"));
    assert!(help.contains("Device/DNS/Client/Enable"));
    assert!(help.contains("dhcp"));
}

/// Parse one command line into its command tree.
fn parsed_command(args: &[&str]) -> CliCommand {
    let arguments = std::iter::once("sagemcom").chain(args.iter().copied());
    let cli = Cli::try_parse_from(arguments).expect("the test command parses");
    cli.command
}

/// Select the human view of one command line.
fn command_view(args: &[&str]) -> HumanView {
    HumanView::from_command(&parsed_command(args))
}

/// Select the dry-run human view of one command line.
fn dry_run_view(args: &[&str]) -> HumanView {
    HumanView::human_view_for(&parsed_command(args), true)
}

#[test]
fn test_cli_human_view_from_command_root_leaves_map() {
    // Act
    let views = [
        command_view(&["get", "Device/X"]),
        command_view(&["get", "Device/X", "Device/Y"]),
        command_view(&["tree"]),
        command_view(&["describe", "Device/X"]),
        command_view(&["commands"]),
        command_view(&["paths", "x"]),
        command_view(&["set", "Device/X", "1"]),
        command_view(&["add", "Device/X", "{}"]),
        command_view(&["delete", "Device/X"]),
        command_view(&["rpc", "Device", "reboot"]),
        command_view(&["batch", "actions.json"]),
        command_view(&["login"]),
        command_view(&["logout"]),
    ];

    // Assert
    assert_eq!(
        views,
        [
            HumanView::GetScalar,
            HumanView::GetMulti,
            HumanView::Tree,
            HumanView::Describe,
            HumanView::Commands,
            HumanView::Generic,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Generic,
            HumanView::Login,
            HumanView::Logout,
        ]
    );
}

#[test]
fn test_cli_human_view_from_command_read_leaves_map() {
    // Act
    let views = [
        command_view(&["status"]),
        command_view(&["info"]),
        command_view(&["hosts"]),
        command_view(&["hosts", "--raw"]),
        command_view(&["wan"]),
        command_view(&["wan", "--raw"]),
        command_view(&["fiber"]),
        command_view(&["lan"]),
        command_view(&["dns"]),
        command_view(&["time"]),
        command_view(&["voice"]),
        command_view(&["usb"]),
        command_view(&["leds"]),
        command_view(&["leds", "on"]),
    ];

    // Assert
    assert_eq!(
        views,
        [
            HumanView::Status,
            HumanView::Info,
            HumanView::Hosts,
            HumanView::Generic,
            HumanView::Wan,
            HumanView::Generic,
            HumanView::Fiber,
            HumanView::Lan,
            HumanView::Dns,
            HumanView::Time,
            HumanView::Voice,
            HumanView::Usb,
            HumanView::Leds,
            HumanView::Write,
        ]
    );
}

#[test]
fn test_cli_human_view_from_command_host_leaves_map() {
    // Act
    let views = [
        command_view(&["host", "show", "laptop"]),
        command_view(&["host", "rename", "1", "desk"]),
        command_view(&["host", "set-type", "1", "TV"]),
        command_view(&["host", "forget", "1"]),
        command_view(&["host", "block", "1", "--hours", "4"]),
        command_view(&["host", "unblock", "1"]),
        command_view(&["host", "hide", "1"]),
        command_view(&["host", "unhide", "1"]),
    ];

    // Assert
    assert_eq!(
        views,
        [
            HumanView::HostShow,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
        ]
    );
}

#[test]
fn test_cli_human_view_from_command_wifi_leaves_map() {
    // Act
    let views = [
        command_view(&["wifi", "list"]),
        command_view(&["wifi", "show", "PRIV1"]),
        command_view(&["wifi", "set", "PRIV1", "--ssid", "x"]),
        command_view(&["wifi", "radios"]),
        command_view(&["wifi", "radio-set", "RADIO5G", "--channel", "auto"]),
        command_view(&["wifi", "radio-advanced", "RADIO2G4"]),
        command_view(&["wifi", "steering", "show"]),
        command_view(&["wifi", "steering", "set", "--enable"]),
        command_view(&["wifi", "mac-filter", "show", "PRIV1"]),
        command_view(&["wifi", "mac-filter", "set", "PRIV1", "--mode", "blacklist"]),
        command_view(&["wifi", "wps", "PRIV1"]),
        command_view(&["wifi", "scan"]),
        command_view(&["wifi", "clients"]),
        command_view(&["wifi", "neighbors"]),
    ];

    // Assert
    assert_eq!(
        views,
        [
            HumanView::WifiList,
            HumanView::WifiShow,
            HumanView::Write,
            HumanView::WifiRadios,
            HumanView::Write,
            HumanView::WifiRadioAdvanced,
            HumanView::WifiSteering,
            HumanView::Write,
            HumanView::WifiMacFilter,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::WifiClients,
            HumanView::Generic,
        ]
    );
}

#[test]
fn test_cli_human_view_from_command_network_groups_map() {
    // Act
    let views = [
        command_view(&["dhcp", "leases"]),
        command_view(&["dhcp", "reservations"]),
        command_view(&["dhcp", "reserve", "AA:BB:CC:00:00:01", "192.0.2.50"]),
        command_view(&["dhcp", "unreserve", "RES_1"]),
        command_view(&["dhcp", "set", "--enable"]),
        command_view(&["portfw", "list"]),
        command_view(&["portfw", "add", "--ip", "192.0.2.10", "--ext-port", "443"]),
        command_view(&["portfw", "rm", "1"]),
        command_view(&["portfw", "enable", "1"]),
        command_view(&["portfw", "disable", "1"]),
        command_view(&["dmz", "show"]),
        command_view(&["dmz", "set", "192.0.2.10"]),
        command_view(&["dmz", "off"]),
        command_view(&["upnp", "show"]),
        command_view(&["upnp", "on"]),
        command_view(&["upnp", "off"]),
    ];

    // Assert
    assert_eq!(
        views,
        [
            HumanView::DhcpLeases,
            HumanView::DhcpReservations,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Portfw,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Dmz,
            HumanView::Write,
            HumanView::Write,
            HumanView::Upnp,
            HumanView::Write,
            HumanView::Write,
        ]
    );
}

#[test]
fn test_cli_human_view_from_command_firewall_ddns_diag_map() {
    // Act
    let views = [
        command_view(&["firewall", "show"]),
        command_view(&["firewall", "level", "low"]),
        command_view(&["firewall", "ping", "on"]),
        command_view(&["firewall", "set", "--port-scan-detection", "on"]),
        command_view(&["ddns", "show"]),
        command_view(&["ddns", "set", "--service", "dyndns"]),
        command_view(&["diag", "arp"]),
        command_view(&["diag", "ping", "example.com"]),
        command_view(&["diag", "traceroute", "example.com"]),
        command_view(&["diag", "nslookup", "example.com"]),
        command_view(&["diag", "arping"]),
        command_view(&["diag", "dhcp-servers"]),
        command_view(&["diag", "speedtest"]),
        command_view(&["diag", "speedtest-results"]),
    ];

    // Assert
    assert_eq!(
        views,
        [
            HumanView::Firewall,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Ddns,
            HumanView::Write,
            HumanView::DiagArp,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::DiagSpeedtestResults,
        ]
    );
}

#[test]
fn test_cli_human_view_from_command_system_daemon_config_map() {
    // Act
    let views = [
        command_view(&["system", "logs"]),
        command_view(&["system", "logs", "--save", "/tmp/log.txt"]),
        command_view(&["system", "accounts"]),
        command_view(&["system", "reboot"]),
        command_view(&["system", "factory-reset"]),
        command_view(&["system", "password", "--new", "secret"]),
        command_view(&["daemon", "status"]),
        command_view(&["daemon", "config", "show"]),
        command_view(&["daemon", "check-now"]),
        command_view(&["daemon", "reboot"]),
        command_view(&["daemon", "stop"]),
        command_view(&["daemon", "reload"]),
        command_view(&["config", "init"]),
        command_view(&["config", "path"]),
        command_view(&["config", "list"]),
        command_view(&["config", "get", "modem.host"]),
        command_view(&["config", "set", "modem.host", "192.0.2.1"]),
        command_view(&["config", "migrate"]),
        command_view(&["config", "doctor"]),
        command_view(&["dns", "set", "--relay-enable"]),
        command_view(&["time", "set", "--enable"]),
    ];

    // Assert
    assert_eq!(
        views,
        [
            HumanView::Generic,
            HumanView::SystemLogsSaved,
            HumanView::SystemAccounts,
            HumanView::Write,
            HumanView::Write,
            HumanView::Write,
            HumanView::DaemonStatus,
            HumanView::DaemonConfig,
            HumanView::DaemonCheck,
            HumanView::DaemonReboot,
            HumanView::DaemonStop,
            HumanView::DaemonReload,
            HumanView::ConfigInit,
            HumanView::ConfigPath,
            HumanView::ConfigList,
            HumanView::ConfigScalar,
            HumanView::ConfigSet,
            HumanView::ConfigMigrate,
            HumanView::ConfigDoctor,
            HumanView::Write,
            HumanView::Write,
        ]
    );
}

#[test]
fn test_cli_human_view_for_dry_run_selects_preview_only_for_write_views() {
    // Act
    let views = [
        dry_run_view(&["set", "Device/X", "1"]),
        dry_run_view(&["daemon", "reboot"]),
        dry_run_view(&["status"]),
        dry_run_view(&["wifi", "steering", "set", "--enable"]),
    ];

    // Assert
    assert_eq!(
        views,
        [
            HumanView::DryRun,
            HumanView::DryRun,
            HumanView::Status,
            HumanView::DryRun,
        ]
    );
}

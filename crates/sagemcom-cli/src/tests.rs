// SPDX-License-Identifier: MIT

use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use sagemcom_config::{ColorMode, ColorName, ColorsConfig, Config, OutputConfig, OutputFormat};
use serde_json::json;

use crate::cli::{CliError, ColorChoice, Format, GlobalArgs, RunOutput};
use crate::daemon_client::{DaemonError, DaemonKind};
use crate::output::human::Palette;

/// Report one fixed I/O failure from every write.
struct FailingWriter {
    kind: io::ErrorKind,
}

impl io::Write for FailingWriter {
    fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
        Err(io::Error::from(self.kind))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn test_cli_package_is_named_for_the_binary() {
    // Arrange
    let expected = "sagemcom-cli";

    // Act
    let actual = env!("CARGO_PKG_NAME");

    // Assert
    assert_eq!(actual, expected);
}

/// Build one run output from a text and a list of warnings.
fn run_output(text: &str, warnings: &[&str]) -> RunOutput {
    RunOutput {
        text: text.to_owned(),
        warnings: warnings
            .iter()
            .map(|warning| (*warning).to_owned())
            .collect(),
        exit_code: 0,
    }
}

/// Build one style with the default palette.
fn style(format: Format, color: bool) -> super::Style {
    super::Style {
        format,
        color,
        palette: Palette::default(),
    }
}

/// Build the machine JSON style for envelope assertions.
fn json_style() -> super::Style {
    style(Format::Json, false)
}

/// Build the plain human style for default error and warning assertions.
fn human_plain_style() -> super::Style {
    style(Format::Human, false)
}

/// Run one output write into fresh buffers with one style.
fn write_output(output: &RunOutput, style: &super::Style) -> (ExitCode, Vec<u8>, Vec<u8>) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = {
        let mut streams = super::OutputStreams {
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        super::write_run_output_to(&mut streams, output, style)
    };
    (code, stdout, stderr)
}

#[test]
fn test_main_write_output_writes_text_to_stdout() {
    // Arrange
    let output = run_output("{\"serial\":\"A1B2\"}\n", &[]);
    let style = human_plain_style();

    // Act
    let (code, stdout, stderr) = write_output(&output, &style);

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, b"{\"serial\":\"A1B2\"}\n");
    assert_eq!(stderr, b"");
}

#[test]
fn test_main_write_output_empty_text_writes_nothing() {
    // Arrange
    let output = run_output("", &[]);
    let style = human_plain_style();

    // Act
    let (code, stdout, stderr) = write_output(&output, &style);

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, b"");
    assert_eq!(stderr, b"");
}

#[test]
fn test_main_write_output_writes_warnings_first() {
    // Arrange
    let output = run_output("x\n", &["w1", "w2"]);
    let style = human_plain_style();

    // Act
    let (code, stdout, stderr) = write_output(&output, &style);

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, b"w1\nw2\n");
    assert_eq!(stdout, b"x\n");
}

#[test]
fn test_main_write_output_warnings_with_empty_text() {
    // Arrange
    let output = run_output("", &["w"]);
    let style = human_plain_style();

    // Act
    let (code, stdout, stderr) = write_output(&output, &style);

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, b"");
    assert_eq!(stderr, b"w\n");
}

#[test]
fn test_main_write_output_warning_color_on_styles_lines() {
    // Arrange
    let output = run_output("", &["w1", "w2"]);
    let style = style(Format::Human, true);

    // Act
    let (code, stdout, stderr) = write_output(&output, &style);

    // Assert — the default configured warn color is bright yellow (93).
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, b"");
    assert_eq!(stderr, b"\x1b[93mw1\x1b[0m\n\x1b[93mw2\x1b[0m\n");
}

#[test]
fn test_main_write_output_warning_uses_custom_palette() {
    // Arrange
    let output = run_output("", &["w"]);
    let colors = ColorsConfig {
        warn: ColorName::Red,
        ..Default::default()
    };
    let style = super::Style {
        format: Format::Human,
        color: true,
        palette: Palette::from_config(&colors),
    };

    // Act
    let (code, _stdout, stderr) = write_output(&output, &style);

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, b"\x1b[31mw\x1b[0m\n");
}

#[test]
fn test_main_write_output_broken_pipe_is_success() {
    // Arrange
    let output = run_output("x\n", &[]);
    let style = human_plain_style();
    let mut stdout = FailingWriter {
        kind: io::ErrorKind::BrokenPipe,
    };
    let mut stderr = Vec::new();

    // Act
    let code = {
        let mut streams = super::OutputStreams {
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        super::write_run_output_to(&mut streams, &output, &style)
    };

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
}

#[test]
fn test_main_write_output_other_error_is_failure() {
    // Arrange
    let output = run_output("x\n", &[]);
    let style = human_plain_style();
    let mut stdout = FailingWriter {
        kind: io::ErrorKind::Other,
    };
    let mut stderr = Vec::new();

    // Act
    let code = {
        let mut streams = super::OutputStreams {
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        super::write_run_output_to(&mut streams, &output, &style)
    };

    // Assert
    assert_eq!(code, ExitCode::FAILURE);
}

#[test]
fn test_main_write_output_warning_broken_pipe_keeps_success() {
    // Arrange
    let output = run_output("x\n", &["w"]);
    let style = human_plain_style();
    let mut stdout = Vec::new();
    let mut stderr = FailingWriter {
        kind: io::ErrorKind::BrokenPipe,
    };

    // Act
    let code = {
        let mut streams = super::OutputStreams {
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        super::write_run_output_to(&mut streams, &output, &style)
    };

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, b"x\n");
}

#[test]
fn test_main_write_output_warning_other_error_is_failure() {
    // Arrange
    let output = run_output("x\n", &["w"]);
    let style = human_plain_style();
    let mut stdout = Vec::new();
    let mut stderr = FailingWriter {
        kind: io::ErrorKind::Other,
    };

    // Act
    let code = {
        let mut streams = super::OutputStreams {
            stdout: &mut stdout,
            stderr: &mut stderr,
        };
        super::write_run_output_to(&mut streams, &output, &style)
    };

    // Assert
    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, b"");
}

#[test]
fn test_main_write_error_writes_envelope_to_stderr() {
    // Arrange
    let error = CliError::Usage("bad flag".to_owned());
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(2));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"usage\",\"message\":\"bad flag\"}}\n"
    );
}

#[test]
fn test_main_write_error_broken_pipe_keeps_exit_code() {
    // Arrange
    let error = CliError::Usage("bad flag".to_owned());
    let mut writer = FailingWriter {
        kind: io::ErrorKind::BrokenPipe,
    };

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(2));
}

#[test]
fn test_main_write_error_other_error_is_failure() {
    // Arrange
    let error = CliError::Usage("bad flag".to_owned());
    let mut writer = FailingWriter {
        kind: io::ErrorKind::Other,
    };

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::FAILURE);
}

#[test]
fn test_main_write_error_confirmation_envelope_has_actions() {
    // Arrange
    let message = "this action is destructive; re-run with --yes";
    let error = CliError::Confirmation {
        message: message.to_owned(),
        actions: Some(json!([{"method": "deleteChild", "xpath": "Device.WiFi"}])),
    };
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(6));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"confirmation_required\",\"message\":\"this action is destructive; re-run with --yes\",\"actions\":[{\"method\":\"deleteChild\",\"xpath\":\"Device.WiFi\"}]}}\n"
    );
}

#[test]
fn test_main_write_error_confirmation_without_actions_has_no_actions_key() {
    // Arrange — the oracle's batch confirmation carries no action list.
    let message = "batch contains destructive actions; re-run with --yes";
    let error = CliError::Confirmation {
        message: message.to_owned(),
        actions: None,
    };
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(6));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"confirmation_required\",\"message\":\"batch contains destructive actions; re-run with --yes\"}}\n"
    );
}

#[test]
fn test_main_write_error_not_found_envelope_has_no_extras() {
    // Arrange
    let error = CliError::NotFound {
        what: "host".to_owned(),
        ident: "x".to_owned(),
    };
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(7));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"not_found\",\"message\":\"no host matching 'x'\"}}\n"
    );
}

#[test]
fn test_main_write_error_daemon_validation_envelope_keeps_field() {
    // Arrange — a 400 keeps the offending field in the envelope.
    let error = CliError::Daemon(DaemonError::Response {
        status: 400,
        kind: DaemonKind::Validation,
        message: "daemon.interval_secs must be > 0".to_owned(),
        field: Some("daemon.interval_secs".to_owned()),
    });
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(2));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"validation\",\"message\":\"daemon.interval_secs must be > 0\",\"field\":\"daemon.interval_secs\"}}\n"
    );
}

#[test]
fn test_main_write_error_daemon_response_without_field_has_no_extras() {
    // Arrange
    let error = CliError::Daemon(DaemonError::Response {
        status: 500,
        kind: DaemonKind::Internal,
        message: "unexpected daemon failure".to_owned(),
        field: None,
    });
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(4));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"internal\",\"message\":\"unexpected daemon failure\"}}\n"
    );
}

#[test]
fn test_main_write_error_daemon_transport_has_no_extras() {
    // Arrange
    let error = CliError::Daemon(DaemonError::Transport(
        "daemon socket not found: /tmp/d.sock".to_owned(),
    ));
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(5));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"network\",\"message\":\"daemon socket not found: /tmp/d.sock\"}}\n"
    );
}

#[test]
fn test_main_write_error_router_envelope_has_code_and_xpath() {
    // Arrange — the oracle XmoError envelope carries the raw description,
    // `code` and `xpath` (`cli.py:218-220`).
    let error = CliError::Api(sagemcom_api::ApiError::Router(sagemcom_api::RouterError {
        description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
        code: Some(16_777_248),
        xpath: Some("Device/Nope".to_owned()),
    }));
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(4));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"router\",\"message\":\"XMO_UNKNOWN_PATH_ERR\",\"code\":16777248,\"xpath\":\"Device/Nope\"}}\n"
    );
}

#[test]
fn test_main_write_error_router_envelope_without_code() {
    // Arrange
    let error = CliError::Api(sagemcom_api::ApiError::Router(sagemcom_api::RouterError {
        description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
        code: None,
        xpath: Some("Device/Nope".to_owned()),
    }));
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(4));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"router\",\"message\":\"XMO_UNKNOWN_PATH_ERR\",\"xpath\":\"Device/Nope\"}}\n"
    );
}

#[test]
fn test_main_write_error_router_envelope_without_xpath() {
    // Arrange
    let error = CliError::Api(sagemcom_api::ApiError::Router(sagemcom_api::RouterError {
        description: "XMO_ACCESS_RESTRICTION_ERR".to_owned(),
        code: Some(16_777_240),
        xpath: None,
    }));
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(4));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"router\",\"message\":\"XMO_ACCESS_RESTRICTION_ERR\",\"code\":16777240}}\n"
    );
}

#[test]
fn test_main_write_error_router_envelope_without_extras() {
    // Arrange
    let error = CliError::Api(sagemcom_api::ApiError::Router(sagemcom_api::RouterError {
        description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
        code: None,
        xpath: None,
    }));
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &json_style());

    // Assert
    assert_eq!(code, ExitCode::from(4));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"router\",\"message\":\"XMO_UNKNOWN_PATH_ERR\"}}\n"
    );
}

#[test]
fn test_main_write_error_human_default_renders_one_line() {
    // Arrange
    let error = CliError::Usage("bad flag".to_owned());
    let style = human_plain_style();
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &style);

    // Assert
    assert_eq!(code, ExitCode::from(2));
    assert_eq!(writer, b"error: bad flag\n");
}

#[test]
fn test_main_write_error_human_color_on_styles_error_label() {
    // Arrange
    let error = CliError::Usage("bad flag".to_owned());
    let style = style(Format::Human, true);
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &style);

    // Assert
    assert_eq!(code, ExitCode::from(2));
    assert_eq!(writer, b"\x1b[91merror:\x1b[0m bad flag\n");
}

#[test]
fn test_main_write_error_human_router_renders_scalar_extras() {
    // Arrange
    let error = CliError::Api(sagemcom_api::ApiError::Router(sagemcom_api::RouterError {
        description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
        code: Some(16_777_248),
        xpath: Some("Device/Nope".to_owned()),
    }));
    let style = human_plain_style();
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &style);

    // Assert
    assert_eq!(code, ExitCode::from(4));
    assert_eq!(
        writer,
        b"error: XMO_UNKNOWN_PATH_ERR\n  code: 16777248\n  xpath: Device/Nope\n"
    );
}

#[test]
fn test_main_write_error_human_confirmation_renders_actions_table() {
    // Arrange
    let error = CliError::Confirmation {
        message: "this action is destructive; re-run with --yes".to_owned(),
        actions: Some(json!([{"method": "deleteChild", "xpath": "Device.WiFi"}])),
    };
    let style = human_plain_style();
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &style);

    // Assert
    assert_eq!(code, ExitCode::from(6));
    assert_eq!(
        writer,
        b"error: this action is destructive; re-run with --yes\n  actions:\n    method       xpath\n    deleteChild  Device.WiFi\n"
    );
}

#[test]
fn test_main_write_error_human_custom_palette_styles_roles() {
    // Arrange
    let error = CliError::Api(sagemcom_api::ApiError::Router(sagemcom_api::RouterError {
        description: "XMO_UNKNOWN_PATH_ERR".to_owned(),
        code: Some(16_777_248),
        xpath: Some("Device/Nope".to_owned()),
    }));
    let colors = ColorsConfig {
        error: ColorName::Green,
        key: ColorName::Cyan,
        ..Default::default()
    };
    let style = super::Style {
        format: Format::Human,
        color: true,
        palette: Palette::from_config(&colors),
    };
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &style);

    // Assert
    assert_eq!(code, ExitCode::from(4));
    assert_eq!(
        writer,
        b"\x1b[32merror:\x1b[0m XMO_UNKNOWN_PATH_ERR\n  \x1b[36mcode\x1b[0m: 16777248\n  \x1b[36mxpath\x1b[0m: Device/Nope\n"
    );
}

#[test]
fn test_main_write_error_machine_pretty_keeps_envelope_bytes() {
    // Arrange
    let error = CliError::Usage("bad flag".to_owned());
    let style = style(Format::Pretty, true);
    let mut writer = Vec::new();

    // Act
    let code = super::write_error_to(&mut writer, &error, &style);

    // Assert
    assert_eq!(code, ExitCode::from(2));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"usage\",\"message\":\"bad flag\"}}\n"
    );
}

/// Build one global args value that selects one explicit configuration path.
fn global_with_config(path: PathBuf) -> GlobalArgs {
    GlobalArgs {
        config: Some(path),
        ..GlobalArgs::default()
    }
}

#[test]
fn test_main_error_style_from_auto_and_explicit_modes_follow_stderr_tty() {
    // Arrange
    let cases = [
        (ColorMode::Auto, false),
        (ColorMode::Auto, true),
        (ColorMode::Always, false),
        (ColorMode::Always, true),
        (ColorMode::Never, false),
        (ColorMode::Never, true),
    ];

    // Act
    let enabled = cases.map(|(mode, is_tty)| {
        let output = OutputConfig {
            color: mode,
            ..Default::default()
        };
        super::error_style_from(&GlobalArgs::default(), &output, is_tty).color
    });

    // Assert
    assert_eq!(enabled, [false, true, true, true, false, false]);
}

#[test]
fn test_main_error_style_format_flag_wins_over_config() {
    // Arrange
    let global = GlobalArgs {
        output: Some(Format::Tsv),
        ..GlobalArgs::default()
    };
    let output = OutputConfig {
        format: OutputFormat::Json,
        ..Default::default()
    };

    // Act
    let style = super::error_style_from(&global, &output, false);

    // Assert
    assert_eq!(style.format, Format::Tsv);
}

#[test]
fn test_main_error_style_format_uses_config_without_flag() {
    // Arrange
    let global = GlobalArgs::default();
    let output = OutputConfig {
        format: OutputFormat::Json,
        ..Default::default()
    };

    // Act
    let style = super::error_style_from(&global, &output, false);

    // Assert
    assert_eq!(style.format, Format::Json);
}

#[test]
fn test_main_error_style_color_flag_never_overrides_config_always() {
    // Arrange
    let global = GlobalArgs {
        color: Some(ColorChoice::Never),
        ..GlobalArgs::default()
    };
    let output = OutputConfig {
        color: ColorMode::Always,
        ..Default::default()
    };

    // Act
    let style = super::error_style_from(&global, &output, true);

    // Assert
    assert!(!style.color);
}

#[test]
fn test_main_error_style_color_flag_always_overrides_config_never() {
    // Arrange
    let global = GlobalArgs {
        color: Some(ColorChoice::Always),
        ..GlobalArgs::default()
    };
    let output = OutputConfig {
        color: ColorMode::Never,
        ..Default::default()
    };

    // Act
    let style = super::error_style_from(&global, &output, false);

    // Assert
    assert!(style.color);
}

#[test]
fn test_main_error_style_palette_uses_config_colors() {
    // Arrange
    let output = OutputConfig {
        colors: ColorsConfig {
            key: ColorName::Magenta,
            error: ColorName::Cyan,
            ..Default::default()
        },
        ..Default::default()
    };

    // Act
    let style = super::error_style_from(&GlobalArgs::default(), &output, false);

    // Assert
    assert_eq!(style.palette, Palette::from_config(&output.colors));
}

#[test]
fn test_main_early_style_missing_config_falls_back_to_human_auto_defaults()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the explicit config path does not exist.
    let dir = tempfile::TempDir::new()?;
    let global = global_with_config(dir.path().join("missing.toml"));

    // Act
    let style = super::early_style(&global, false);

    // Assert
    assert_eq!(
        style,
        super::Style {
            format: Format::Human,
            color: false,
            palette: Palette::default(),
        }
    );
    Ok(())
}

#[test]
fn test_main_early_style_missing_config_auto_color_follows_tty()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the fallback color mode is auto, so a TTY turns color on.
    let dir = tempfile::TempDir::new()?;
    let global = global_with_config(dir.path().join("missing.toml"));

    // Act
    let style = super::early_style(&global, true);

    // Assert
    assert_eq!(style.format, Format::Human);
    assert!(style.color);
    assert_eq!(style.palette, Palette::default());
    Ok(())
}

#[test]
fn test_main_early_style_invalid_config_falls_back_to_defaults()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the file exists but does not parse as configuration.
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "this is not toml =")?;
    let global = global_with_config(path);

    // Act
    let style = super::early_style(&global, false);

    // Assert
    assert_eq!(
        style,
        super::Style {
            format: Format::Human,
            color: false,
            palette: Palette::default(),
        }
    );
    Ok(())
}

#[test]
fn test_main_early_style_reads_config_output_settings() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let dir = tempfile::TempDir::new()?;
    let path = dir.path().join("config.toml");
    let config = Config {
        output: OutputConfig {
            format: OutputFormat::Json,
            color: ColorMode::Always,
            colors: ColorsConfig {
                error: ColorName::Green,
                ..Default::default()
            },
        },
        ..Default::default()
    };
    std::fs::write(&path, sagemcom_config::render(&config))?;
    let global = global_with_config(path);

    // Act
    let style = super::early_style(&global, false);

    // Assert
    assert_eq!(style.format, Format::Json);
    assert!(style.color);
    assert_eq!(style.palette, Palette::from_config(&config.output.colors));
    Ok(())
}

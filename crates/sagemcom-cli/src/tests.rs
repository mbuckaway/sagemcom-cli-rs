// SPDX-License-Identifier: MIT

use std::io;
use std::process::ExitCode;

use serde_json::json;

use crate::cli::{CliError, RunOutput};
use crate::daemon_client::{DaemonError, DaemonKind};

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

#[test]
fn test_main_write_output_writes_text_to_stdout() {
    // Arrange
    let output = run_output("{\"serial\":\"A1B2\"}\n", &[]);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    // Act
    let code = super::write_run_output_to(&mut stdout, &mut stderr, &output);

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, b"{\"serial\":\"A1B2\"}\n");
    assert_eq!(stderr, b"");
}

#[test]
fn test_main_write_output_empty_text_writes_nothing() {
    // Arrange
    let output = run_output("", &[]);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    // Act
    let code = super::write_run_output_to(&mut stdout, &mut stderr, &output);

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, b"");
    assert_eq!(stderr, b"");
}

#[test]
fn test_main_write_output_writes_warnings_first() {
    // Arrange
    let output = run_output("x\n", &["w1", "w2"]);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    // Act
    let code = super::write_run_output_to(&mut stdout, &mut stderr, &output);

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, b"w1\nw2\n");
    assert_eq!(stdout, b"x\n");
}

#[test]
fn test_main_write_output_warnings_with_empty_text() {
    // Arrange
    let output = run_output("", &["w"]);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    // Act
    let code = super::write_run_output_to(&mut stdout, &mut stderr, &output);

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, b"");
    assert_eq!(stderr, b"w\n");
}

#[test]
fn test_main_write_output_broken_pipe_is_success() {
    // Arrange
    let output = run_output("x\n", &[]);
    let mut stdout = FailingWriter {
        kind: io::ErrorKind::BrokenPipe,
    };
    let mut stderr = Vec::new();

    // Act
    let code = super::write_run_output_to(&mut stdout, &mut stderr, &output);

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
}

#[test]
fn test_main_write_output_other_error_is_failure() {
    // Arrange
    let output = run_output("x\n", &[]);
    let mut stdout = FailingWriter {
        kind: io::ErrorKind::Other,
    };
    let mut stderr = Vec::new();

    // Act
    let code = super::write_run_output_to(&mut stdout, &mut stderr, &output);

    // Assert
    assert_eq!(code, ExitCode::FAILURE);
}

#[test]
fn test_main_write_output_warning_broken_pipe_keeps_success() {
    // Arrange
    let output = run_output("x\n", &["w"]);
    let mut stdout = Vec::new();
    let mut stderr = FailingWriter {
        kind: io::ErrorKind::BrokenPipe,
    };

    // Act
    let code = super::write_run_output_to(&mut stdout, &mut stderr, &output);

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, b"x\n");
}

#[test]
fn test_main_write_output_warning_other_error_is_failure() {
    // Arrange
    let output = run_output("x\n", &["w"]);
    let mut stdout = Vec::new();
    let mut stderr = FailingWriter {
        kind: io::ErrorKind::Other,
    };

    // Act
    let code = super::write_run_output_to(&mut stdout, &mut stderr, &output);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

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
    let code = super::write_error_to(&mut writer, &error);

    // Assert
    assert_eq!(code, ExitCode::from(4));
    assert_eq!(
        writer,
        b"{\"error\":{\"type\":\"router\",\"message\":\"XMO_UNKNOWN_PATH_ERR\"}}\n"
    );
}

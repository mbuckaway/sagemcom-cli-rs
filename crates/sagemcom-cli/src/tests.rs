// SPDX-License-Identifier: MIT

use std::io;
use std::process::ExitCode;

use serde_json::json;

use crate::cli::CliError;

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

#[test]
fn test_main_write_result_writes_json_to_stdout() {
    // Arrange
    let mut writer = Vec::new();

    // Act
    let code = super::write_result_to(&mut writer, &json!({"serial": "A1B2"}));

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(writer, b"{\"serial\":\"A1B2\"}\n");
}

#[test]
fn test_main_write_result_broken_pipe_is_success() {
    // Arrange
    let mut writer = FailingWriter {
        kind: io::ErrorKind::BrokenPipe,
    };

    // Act
    let code = super::write_result_to(&mut writer, &json!({"serial": "A1B2"}));

    // Assert
    assert_eq!(code, ExitCode::SUCCESS);
}

#[test]
fn test_main_write_result_other_error_is_failure() {
    // Arrange
    let mut writer = FailingWriter {
        kind: io::ErrorKind::Other,
    };

    // Act
    let code = super::write_result_to(&mut writer, &json!(1));

    // Assert
    assert_eq!(code, ExitCode::FAILURE);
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

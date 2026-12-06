// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

//! Run one `sagemcom` command.
//!
//! On success the command writes compact JSON to stdout and exits 0. On
//! failure it writes the `{"error":{…}}` envelope to stderr and exits with the
//! code that [`exit::exit_code`] maps. The error type names are the lower snake
//! case strings of [`exit::error_type`]; the message never holds the password
//! or the auth key.

use std::io;
use std::process::ExitCode;

use clap::Parser;
use serde_json::Value;

pub mod cli;
pub mod config;
pub mod exit;
pub mod output;

use cli::{Cli, CliError, run};

#[cfg(test)]
mod tests;

/// Write the result to stdout, or the error envelope to stderr.
fn main() -> ExitCode {
    let cli = Cli::parse();
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return ExitCode::FAILURE;
    };
    match runtime.block_on(run(cli)) {
        Ok(value) => write_result(&value),
        Err(error) => write_error(&error),
    }
}

/// Write the compact JSON result to stdout.
///
/// A failed write exits 1, the `DESIGN.md` §12.3 unexpected code. No command
/// error maps to 1.
fn write_result(value: &Value) -> ExitCode {
    let text = output::render_json(value);
    match output::write_stdout(&mut io::stdout(), &text) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// Write the error envelope to stderr and return the mapped exit code.
fn write_error(error: &CliError) -> ExitCode {
    let extras = serde_json::Map::new();
    let text = output::render_error(exit::error_type(error), &error.to_string(), &extras);
    let _ = output::write_stderr(&mut io::stderr(), &text);
    ExitCode::from(exit::exit_code(error))
}

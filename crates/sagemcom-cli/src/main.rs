// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

//! Run one `sagemcom` command.
//!
//! On success the command writes the rendered text to stdout, any warnings to
//! stderr first, and exits 0. An empty text writes nothing. Warnings use the
//! configured warn color when stderr color is on.
//!
//! On failure it writes the selected format's error to stderr and exits with
//! the code that [`exit::exit_code`] maps. The human format writes
//! `error: <message>` with indented extras; the machine formats keep the
//! `{"error":{…}}` envelope. The error type names are the lower snake case
//! strings of [`exit::error_type`]; the message never holds the password or the
//! auth key.

use std::io::{self, IsTerminal};
use std::process::ExitCode;

use clap::Parser;
use sagemcom_config::OutputConfig;
use serde_json::{Map, Value};

pub mod cache;
pub mod cli;
pub mod commands;
pub mod config;
pub mod exit;
pub mod output;

pub use sagemcom_cli::daemon_client;

use cli::{
    Cli, CliError, Format, GlobalArgs, RunOutput, color_enabled, effective_color_mode,
    format_from_config, run,
};
use daemon_client::DaemonError;
use output::human::Palette;

#[cfg(test)]
mod tests;

/// Hold the format, color flag and palette for errors and warnings.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Style {
    /// Set the output format used by errors.
    format: Format,
    /// Set whether stderr color is on.
    color: bool,
    /// Hold the ANSI code of each output role.
    palette: Palette,
}

/// Hold the two output streams of one run.
struct OutputStreams<'a> {
    /// Set the standard output writer.
    stdout: &'a mut dyn io::Write,
    /// Set the standard error writer.
    stderr: &'a mut dyn io::Write,
}

/// Write the result to stdout, or the error to stderr.
fn main() -> ExitCode {
    let cli = Cli::parse();
    let style = early_style(&cli.global, io::stderr().is_terminal());
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return ExitCode::FAILURE;
    };
    match runtime.block_on(run(cli)) {
        Ok(result) => write_run_output(&result, &style),
        Err(error) => write_error(&error, &style),
    }
}

/// Write the warnings to stderr, then the text to stdout.
///
/// A write that fails for any reason other than a closed pipe exits 1, the
/// `DESIGN.md` §12.3 unexpected code. No command error maps to 1.
fn write_run_output(run_output: &RunOutput, style: &Style) -> ExitCode {
    let mut stdout = io::stdout();
    let mut stderr = io::stderr();
    let mut streams = OutputStreams {
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    write_run_output_to(&mut streams, run_output, style)
}

/// Write one run output to the given streams.
fn write_run_output_to(
    streams: &mut OutputStreams<'_>,
    run_output: &RunOutput,
    style: &Style,
) -> ExitCode {
    for warning in &run_output.warnings {
        let text = format!("{}\n", style.palette.style_warn(style.color, warning));
        if let Err(error) = output::write_stderr(&mut *streams.stderr, &text)
            && error.kind() != io::ErrorKind::BrokenPipe
        {
            return ExitCode::FAILURE;
        }
    }
    if run_output.text.is_empty() {
        return ExitCode::from(run_output.exit_code);
    }
    match output::write_stdout(&mut *streams.stdout, &run_output.text) {
        Ok(()) => ExitCode::from(run_output.exit_code),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
            ExitCode::from(run_output.exit_code)
        }
        Err(_) => ExitCode::FAILURE,
    }
}

/// Write the error to stderr and return the mapped exit code.
fn write_error(error: &CliError, style: &Style) -> ExitCode {
    write_error_to(&mut io::stderr(), error, style)
}

/// Write the error to one writer and return the mapped exit code.
fn write_error_to(writer: &mut impl io::Write, error: &CliError, style: &Style) -> ExitCode {
    let extras = error_extras(error);
    let text = if style.format == Format::Human {
        output::render_error_human(
            exit::error_type(error),
            &error.to_string(),
            &output::ErrorRender {
                extras,
                color: style.color,
                palette: style.palette.clone(),
            },
        )
    } else {
        output::render_error(exit::error_type(error), &error.to_string(), &extras)
    };
    match output::write_stderr(writer, &text) {
        Ok(()) => ExitCode::from(exit::exit_code(error)),
        Err(io_error) if io_error.kind() == io::ErrorKind::BrokenPipe => {
            ExitCode::from(exit::exit_code(error))
        }
        Err(_) => ExitCode::FAILURE,
    }
}

/// Resolve the error and warning style before the command runs.
fn early_style(global: &GlobalArgs, stderr_is_tty: bool) -> Style {
    let output_config = early_output_config(global);
    error_style_from(global, &output_config, stderr_is_tty)
}

/// Resolve the error and warning style from the flags and one output config.
fn error_style_from(
    global: &GlobalArgs,
    output_config: &OutputConfig,
    stderr_is_tty: bool,
) -> Style {
    let format = global
        .output
        .unwrap_or_else(|| format_from_config(output_config.format));
    let mode = effective_color_mode(global.color, output_config.color);
    Style {
        format,
        color: color_enabled(mode, stderr_is_tty),
        palette: Palette::from_config(&output_config.colors),
    }
}

/// Read the best-effort output configuration for early error rendering.
///
/// Fall back to the configuration-crate defaults when the path cannot be
/// resolved or the file cannot be read or parsed.
fn early_output_config(global: &GlobalArgs) -> OutputConfig {
    read_early_output_config(global).unwrap_or_else(|| sagemcom_config::Config::default().output)
}

/// Read and parse the configuration file without validating its values.
fn read_early_output_config(global: &GlobalArgs) -> Option<OutputConfig> {
    let path =
        crate::config::resolve_path(global.config.as_deref(), &crate::config::env_var).ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    let config = sagemcom_config::load::parse(&text).ok()?;
    Some(config.output)
}

/// Build the envelope extras for one error.
///
/// A confirmation carries the pending actions when it has them, because the
/// oracle's batch confirmation has none (`cli.py:459-460`). A router error
/// carries `code` and `xpath` when the reply held them (`cli.py:218-220`). A
/// daemon response carries `field` when the daemon named one. Every other
/// error adds nothing.
fn error_extras(error: &CliError) -> Map<String, Value> {
    match error {
        CliError::Confirmation { actions, .. } => {
            let mut extras = Map::new();
            if let Some(actions) = actions {
                extras.insert("actions".to_owned(), actions.clone());
            }
            extras
        }
        CliError::Api(sagemcom_api::ApiError::Router(router)) => {
            let mut extras = Map::new();
            if let Some(code) = router.code {
                extras.insert("code".to_owned(), Value::from(code));
            }
            if let Some(xpath) = &router.xpath {
                extras.insert("xpath".to_owned(), Value::String(xpath.clone()));
            }
            extras
        }
        CliError::Daemon(error) => daemon_extras(error),
        CliError::Usage(_) | CliError::Config(_) | CliError::Api(_) | CliError::NotFound { .. } => {
            Map::new()
        }
    }
}

/// Build the envelope extras for one daemon error.
///
/// A response that names an offending field keeps it, so a validation error
/// says which `config.toml` key it rejected.
fn daemon_extras(error: &DaemonError) -> Map<String, Value> {
    let mut extras = Map::new();
    if let DaemonError::Response {
        field: Some(field), ..
    } = error
    {
        extras.insert("field".to_owned(), Value::String(field.clone()));
    }
    extras
}

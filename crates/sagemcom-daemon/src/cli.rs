// SPDX-License-Identifier: MIT

//! Parse the daemon command line and run one command.
//!
//! The startup prelude parses the arguments, loads and validates `daemon.toml`,
//! then loads the password. The monitor loop and the control plane arrive in
//! later epics, so the prelude stops after it has the inputs.

use std::fmt;
use std::io;
use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::config;

/// Report the exit status of one daemon command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitStatus {
    /// Report success.
    Success,
    /// Report an unexpected runtime failure.
    Failure,
    /// Report invalid usage or an invalid configuration.
    Usage,
    /// Report a missing or rejected credential.
    Authentication,
}

impl ExitStatus {
    /// Return the process exit code.
    ///
    /// The codes follow `DESIGN.md` §10.1: 2 for invalid input, 3 for a
    /// missing or rejected credential, and 0 for success.
    #[must_use]
    pub fn code(self) -> u8 {
        match self {
            Self::Success => 0,
            Self::Failure => 1,
            Self::Usage => 2,
            Self::Authentication => 3,
        }
    }
}

/// Hold the environment lookup and the two writers of one run.
pub struct RunContext<'a> {
    /// Look up one environment value.
    pub env: &'a dyn Fn(&str) -> Option<String>,
    /// Write successful output here.
    pub stdout: &'a mut dyn io::Write,
    /// Write warnings and errors here.
    pub stderr: &'a mut dyn io::Write,
}

impl fmt::Debug for RunContext<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("RunContext").finish_non_exhaustive()
    }
}

/// Parse the `sagemcom-daemon` command line.
#[derive(Debug, Parser)]
#[command(
    name = "sagemcom-daemon",
    version,
    about = "Monitor a Sagemcom modem and reboot it after repeated failures"
)]
pub struct Cli {
    /// Read this configuration file instead of the platform default.
    #[arg(long, global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,
    /// Read the password from this env file instead of the default.
    #[arg(long, global = true, value_name = "PATH")]
    pub env_file: Option<PathBuf>,
    /// Run one operator command instead of the startup check.
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Select one operator command.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Write a commented `daemon.toml` template.
    Init {
        /// Overwrite an existing configuration file.
        #[arg(long)]
        force: bool,
    },
}

/// Run one daemon command and return its exit status.
///
/// # Errors
///
/// Return the error of a write to stdout or stderr.
pub fn run(cli: &Cli, context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    match &cli.command {
        Some(Command::Init { force }) => run_init(cli, *force, context),
        None => run_startup(cli, context),
    }
}

/// Write the template and report whether it landed.
fn run_init(cli: &Cli, force: bool, context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    let Some(path) = config::resolve_config_path(cli.config.as_deref(), context.env) else {
        writeln!(
            context.stderr,
            "error: cannot resolve the config path: set --config or HOME"
        )?;
        return Ok(ExitStatus::Usage);
    };
    match config::init_config(&path, force) {
        Ok(()) => {
            writeln!(context.stdout, "wrote {}", path.display())?;
            Ok(ExitStatus::Success)
        }
        Err(error) => {
            writeln!(context.stderr, "error: {error}")?;
            Ok(ExitStatus::Failure)
        }
    }
}

/// Run the startup prelude: config, validation, then the secret.
fn run_startup(cli: &Cli, context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    let Some(path) = config::resolve_config_path(cli.config.as_deref(), context.env) else {
        writeln!(
            context.stderr,
            "error: cannot resolve the config path: set --config or HOME"
        )?;
        return Ok(ExitStatus::Usage);
    };
    let loaded = match config::load_config(&path) {
        Ok(loaded) => loaded,
        Err(error) => {
            writeln!(context.stderr, "error: {error}")?;
            return Ok(ExitStatus::Usage);
        }
    };
    if loaded.used_defaults {
        writeln!(
            context.stderr,
            "warning: {} not found; using the built-in defaults",
            path.display()
        )?;
    }
    if let Err(error) = loaded.config.validate() {
        writeln!(context.stderr, "error: {error}")?;
        return Ok(ExitStatus::Usage);
    }
    if let Err(error) = config::load_secret(context.env, cli.env_file.as_deref()) {
        writeln!(context.stderr, "error: {error}")?;
        return Ok(ExitStatus::Authentication);
    }
    writeln!(
        context.stderr,
        "configuration valid; the monitor loop is not implemented yet"
    )?;
    Ok(ExitStatus::Success)
}

#[cfg(test)]
mod tests;

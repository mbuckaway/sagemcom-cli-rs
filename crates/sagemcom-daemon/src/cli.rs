// SPDX-License-Identifier: MIT

//! Parse the daemon command line and run the sync commands.
//!
//! The module keeps the operator `init`, `install`, `start`, `uninstall` and
//! `authorize` commands. The monitor loop runs from [`crate::daemon::run`] on
//! the multi-thread runtime that `main` builds. The hidden
//! `--authorize-local-network` flag is an internal mode, and `main` honors it
//! only when the command line names no subcommand.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use clap::{Parser, Subcommand};

use crate::authorize::{self, AuthorizeOutcome};
use crate::config::{self, Platform};
use crate::service;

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
    /// Report a modem that the daemon cannot reach.
    Network,
}

impl ExitStatus {
    /// Return the process exit code.
    ///
    /// The codes follow `DESIGN.md` §10.6: 2 for invalid input, 3 for a
    /// missing or rejected credential, 5 for an unreachable modem, and 0 for
    /// success.
    #[must_use]
    pub fn code(self) -> u8 {
        match self {
            Self::Success => 0,
            Self::Failure => 1,
            Self::Usage => 2,
            Self::Authentication => 3,
            Self::Network => 5,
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
    /// Append the process log to this file instead of the platform default.
    #[arg(long, global = true, value_name = "PATH")]
    pub log_file: Option<PathBuf>,
    /// Grant Local Network access for the macOS app bundle, then exit.
    ///
    /// This internal flag applies only when no subcommand is present.
    #[arg(long, global = true, hide = true)]
    pub authorize_local_network: bool,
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
    /// Render the platform service file and print the enable command.
    Install,
    /// Start the installed platform service.
    Start,
    /// Stop the service and remove its service file.
    Uninstall,
    /// Grant macOS Local Network access by launching the app bundle once.
    Authorize,
}

/// Run one sync command and return its exit status.
///
/// `main` routes the default command to [`crate::daemon::run`], because the
/// monitor loop needs the multi-thread runtime.
///
/// # Errors
///
/// Return the error of a write to stdout or stderr.
pub fn run(cli: &Cli, context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    match &cli.command {
        Some(Command::Init { force }) => run_init(cli, *force, context),
        Some(Command::Install) => run_install(cli, context),
        Some(Command::Start) => run_start(context),
        Some(Command::Uninstall) => run_uninstall(context),
        Some(Command::Authorize) => run_authorize(cli, context),
        None => {
            writeln!(
                context.stderr,
                "error: the monitor loop runs through the async daemon entry"
            )?;
            Ok(ExitStatus::Failure)
        }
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

/// Hold the platform, CLI and running binary of one operator command.
struct OperatorCommand<'a> {
    /// Set the platform of the command.
    platform: Platform,
    /// Hold the parsed command line.
    cli: &'a Cli,
    /// Set the running binary path.
    exe: &'a Path,
}

/// Render the platform service file and print its enable command.
fn run_install(cli: &Cli, context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    let Some(exe) = running_binary(context)? else {
        return Ok(ExitStatus::Failure);
    };
    let command = OperatorCommand {
        platform: config::current_platform(),
        cli,
        exe: &exe,
    };
    install_from_exe(&command, context)
}

/// Return the running binary path, or report that it cannot be found.
fn running_binary(context: &mut RunContext<'_>) -> io::Result<Option<PathBuf>> {
    match std::env::current_exe() {
        Ok(exe) => Ok(Some(exe)),
        Err(error) => {
            writeln!(
                context.stderr,
                "error: cannot find the running binary: {error}"
            )?;
            Ok(None)
        }
    }
}

/// Render the service file for one operator command.
fn install_from_exe(
    command: &OperatorCommand<'_>,
    context: &mut RunContext<'_>,
) -> io::Result<ExitStatus> {
    let binary = service::resolve_daemon_binary(command.exe, context.env);
    let paths = service::InstallPaths {
        binary: &binary,
        running: command.exe,
        config: command.cli.config.as_deref(),
    };
    match service::install(command.platform, paths, context.env) {
        Ok(report) => {
            if command.platform == Platform::MacOs
                && service::resolve_bundle(command.exe, context.env).is_some()
            {
                writeln!(
                    context.stdout,
                    "run `sagemcom-daemon authorize` to grant Local Network access"
                )?;
            }
            writeln!(context.stdout, "{}", report.enable)?;
            Ok(ExitStatus::Success)
        }
        Err(error) => {
            writeln!(context.stderr, "error: {error}")?;
            Ok(error.status())
        }
    }
}

/// Grant Local Network access through the installed app bundle.
fn run_authorize(cli: &Cli, context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    let Some(exe) = running_binary(context)? else {
        return Ok(ExitStatus::Failure);
    };
    let command = OperatorCommand {
        platform: config::current_platform(),
        cli,
        exe: &exe,
    };
    authorize_from_exe(&command, context)
}

/// Run the `authorize` subcommand for one operator command.
fn authorize_from_exe(
    command: &OperatorCommand<'_>,
    context: &mut RunContext<'_>,
) -> io::Result<ExitStatus> {
    let run: &dyn Fn(&[&str]) -> io::Result<()> = &process_command;
    let inputs = authorize::AuthorizeInputs {
        exe: command.exe,
        config: command.cli.config.as_deref(),
        env: context.env,
        run,
    };
    match authorize::subcommand(command.platform, &inputs) {
        Ok(outcome) => report_authorize(outcome, context),
        Err(error) => {
            writeln!(context.stderr, "error: {error}")?;
            Ok(error.status())
        }
    }
}

/// Print the result of one `authorize` command.
fn report_authorize(
    outcome: AuthorizeOutcome,
    context: &mut RunContext<'_>,
) -> io::Result<ExitStatus> {
    match outcome {
        AuthorizeOutcome::NotRequired => {
            writeln!(context.stdout, "{}", authorize::NOT_REQUIRED_MESSAGE)?;
            Ok(ExitStatus::Success)
        }
        AuthorizeOutcome::NoBundle => {
            writeln!(context.stderr, "{}", authorize::NO_BUNDLE_MESSAGE)?;
            Ok(ExitStatus::Network)
        }
        AuthorizeOutcome::Granted => {
            writeln!(context.stdout, "{}", authorize::GRANT_MESSAGE)?;
            Ok(ExitStatus::Success)
        }
        AuthorizeOutcome::Denied => {
            writeln!(context.stderr, "{}", authorize::DENIED_MESSAGE)?;
            Ok(ExitStatus::Network)
        }
        AuthorizeOutcome::LaunchFailed { message } => {
            writeln!(
                context.stderr,
                "{}{message}",
                authorize::LAUNCH_FAILED_PREFIX
            )?;
            Ok(ExitStatus::Failure)
        }
    }
}

/// Stop the platform service and remove its service file.
fn run_uninstall(context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    let run: &dyn Fn(&[&str]) -> io::Result<()> = &process_command;
    match service::uninstall(config::current_platform(), context.env, run) {
        Ok(_) => Ok(ExitStatus::Success),
        Err(error) => {
            writeln!(context.stderr, "error: {error}")?;
            Ok(error.status())
        }
    }
}

/// Start the installed platform service.
fn run_start(context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    let run: &dyn Fn(&[&str]) -> io::Result<()> = &process_command;
    match service::start(config::current_platform(), context.env, run) {
        Ok(report) => {
            writeln!(context.stdout, "started {}", report.service)?;
            Ok(ExitStatus::Success)
        }
        Err(error) => {
            writeln!(context.stderr, "error: {error}")?;
            Ok(error.status())
        }
    }
}

/// Return whether one service command only probes the manager state.
///
/// `launchctl print` prints the full property list to stdout, so the probe
/// must not write to the operator's stdout.
fn is_state_probe(program: &str, rest: &[&str]) -> bool {
    program == "launchctl" && rest.first() == Some(&"print")
}

/// Run one service manager command and reject a non-zero status.
fn process_command(args: &[&str]) -> io::Result<()> {
    let Some((program, rest)) = args.split_first() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the service command is empty",
        ));
    };
    let mut command = std::process::Command::new(program);
    command.args(rest);
    remove_password_env(&mut command);
    let status = if is_state_probe(program, rest) {
        command.stdout(Stdio::null()).stderr(Stdio::piped());
        command.output()?.status
    } else {
        command.status()?
    };
    if status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{program} exited with status {status}"
    )))
}

/// Keep the password out of the service manager child process.
///
/// The stop command needs no credential, and the child must not inherit one
/// from the daemon's environment.
fn remove_password_env(command: &mut std::process::Command) {
    command
        .env_remove(config::PASSWORD_ENV)
        .env_remove(config::PASSWORD_ENV_FALLBACK);
}

#[cfg(test)]
mod tests;

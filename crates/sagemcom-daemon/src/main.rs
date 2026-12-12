// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

//! Run the `sagemcom-daemon` binary.
//!
//! The binary parses the arguments, installs the process log subscriber and
//! branches before it builds the runtime: `init`, `install`, `start`,
//! `uninstall` and `authorize` run sync, and the monitor loop runs on the
//! multi-thread runtime (`DESIGN.md` §3.4, §10.6). The hidden
//! `--authorize-local-network` mode runs before the log subscriber.

use std::io;
use std::process::ExitCode;

use clap::Parser;
use sagemcom_daemon::authorize;
use sagemcom_daemon::cli::{Cli, Command, ExitStatus, RunContext, run};
use sagemcom_daemon::config::process_env;
use sagemcom_daemon::daemon;
use sagemcom_daemon::logging::LogSink;
use tracing_subscriber::EnvFilter;

/// Set the log filter when `RUST_LOG` is absent (`DESIGN.md` §10.6).
const DEFAULT_LOG_FILTER: &str = "info";

fn main() -> ExitCode {
    let cli = Cli::parse();
    let env: &dyn Fn(&str) -> Option<String> = &process_env;
    let mut stdout = io::stdout();
    let mut stderr = io::stderr();
    let mut context = RunContext {
        env,
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    // The hidden flag is an internal mode; a named subcommand always wins.
    if cli.authorize_local_network && cli.command.is_none() {
        return finish(&run_authorize(&cli, &mut context));
    }
    install_logging(&cli, env);
    let status = match &cli.command {
        Some(
            Command::Init { .. }
            | Command::Install
            | Command::Start
            | Command::Uninstall
            | Command::Authorize,
        ) => run(&cli, &mut context),
        None => run_daemon(&cli, &mut context),
    };
    finish(&status)
}

/// Map one run result to a process exit code.
fn finish(status: &io::Result<ExitStatus>) -> ExitCode {
    match status {
        Ok(status) => ExitCode::from(status.code()),
        Err(_) => ExitCode::FAILURE,
    }
}

/// Build the multi-thread runtime.
fn build_runtime() -> io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
}

/// Build the runtime, or report that it cannot start.
fn runtime_or_error(context: &mut RunContext<'_>) -> io::Result<Option<tokio::runtime::Runtime>> {
    match build_runtime() {
        Ok(runtime) => Ok(Some(runtime)),
        Err(error) => {
            writeln!(
                context.stderr,
                "error: cannot start the async runtime: {error}"
            )?;
            Ok(None)
        }
    }
}

/// Run the hidden Local Network authorization mode.
fn run_authorize(cli: &Cli, context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    let Some(runtime) = runtime_or_error(context)? else {
        return Ok(ExitStatus::Failure);
    };
    authorize::run(cli, context, &runtime)
}

/// Build the multi-thread runtime and run the monitor loop.
fn run_daemon(cli: &Cli, context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    let Some(runtime) = runtime_or_error(context)? else {
        return Ok(ExitStatus::Failure);
    };
    runtime.block_on(daemon::run(cli, context))
}

/// Install the one process log subscriber.
fn install_logging(cli: &Cli, env: &dyn Fn(&str) -> Option<String>) {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER));
    let sink = LogSink::from_cli(cli.log_file.as_deref(), env);
    if let Err(error) = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(sink)
        .try_init()
    {
        // A process installs one subscriber; `main` is the only installer, so
        // this branch fires only when a host already set one.
        drop(error);
    }
}

// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

//! Run the `sagemcom-daemon` binary.
//!
//! The binary parses the arguments, installs the process log subscriber and
//! branches before it builds the runtime: `init`, `install`, `start` and
//! `uninstall` run sync, and the monitor loop runs on the multi-thread runtime
//! (`DESIGN.md` §3.4, §10.6).

use std::io;
use std::process::ExitCode;

use clap::Parser;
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
    install_logging(&cli, env);
    let mut stdout = io::stdout();
    let mut stderr = io::stderr();
    let mut context = RunContext {
        env,
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    let status = match &cli.command {
        Some(Command::Init { .. } | Command::Install | Command::Start | Command::Uninstall) => {
            run(&cli, &mut context)
        }
        None => run_daemon(&cli, &mut context),
    };
    match status {
        Ok(status) => ExitCode::from(status.code()),
        Err(_) => ExitCode::FAILURE,
    }
}

/// Build the multi-thread runtime and run the monitor loop.
fn run_daemon(cli: &Cli, context: &mut RunContext<'_>) -> io::Result<ExitStatus> {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            writeln!(
                context.stderr,
                "error: cannot start the async runtime: {error}"
            )?;
            return Ok(ExitStatus::Failure);
        }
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

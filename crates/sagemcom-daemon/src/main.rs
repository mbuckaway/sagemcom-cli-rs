// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

//! Run the `sagemcom-daemon` binary.
//!
//! The binary parses the arguments, installs the process log subscriber and
//! branches before it builds the runtime: `init`, `install` and `uninstall`
//! run sync, and the monitor loop runs on the multi-thread runtime
//! (`DESIGN.md` §3.4, §10.6).

use std::io;
use std::process::ExitCode;

use clap::Parser;
use sagemcom_daemon::cli::{Cli, Command, ExitStatus, RunContext, run};
use sagemcom_daemon::config::process_env;
use sagemcom_daemon::daemon;
use tracing_subscriber::EnvFilter;

/// Set the log filter when `RUST_LOG` is absent (`DESIGN.md` §10.6).
const DEFAULT_LOG_FILTER: &str = "info";

fn main() -> ExitCode {
    let cli = Cli::parse();
    install_logging();
    let mut stdout = io::stdout();
    let mut stderr = io::stderr();
    let env: &dyn Fn(&str) -> Option<String> = &process_env;
    let mut context = RunContext {
        env,
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    let status = match &cli.command {
        Some(Command::Init { .. } | Command::Install | Command::Uninstall) => {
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
fn install_logging() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER));
    if let Err(error) = tracing_subscriber::fmt().with_env_filter(filter).try_init() {
        // A process installs one subscriber; `main` is the only installer, so
        // this branch fires only when a host already set one.
        drop(error);
    }
}

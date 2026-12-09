// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

//! Run the `sagemcom-daemon` binary.
//!
//! The binary parses the arguments, calls `sagemcom_daemon::cli::run` and maps
//! the status to a process exit code. The monitor loop and the control plane
//! arrive in RE11 and RE12.

use std::io;
use std::process::ExitCode;

use clap::Parser;
use sagemcom_daemon::cli::{Cli, RunContext, run};
use sagemcom_daemon::config::process_env;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mut stdout = io::stdout();
    let mut stderr = io::stderr();
    let env: &dyn Fn(&str) -> Option<String> = &process_env;
    let mut context = RunContext {
        env,
        stdout: &mut stdout,
        stderr: &mut stderr,
    };
    match run(&cli, &mut context) {
        Ok(status) => ExitCode::from(status.code()),
        Err(_) => ExitCode::FAILURE,
    }
}

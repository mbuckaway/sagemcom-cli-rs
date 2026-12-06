// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

use std::process::ExitCode;

use clap::Parser;

pub mod cli;
pub mod config;

use cli::{Cli, run};

#[cfg(test)]
mod tests;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return ExitCode::FAILURE;
    };
    match runtime.block_on(run(cli)) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => ExitCode::from(error.exit_code()),
    }
}

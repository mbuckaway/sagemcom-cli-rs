// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

use std::process::ExitCode;

use clap::Parser;

pub mod cli;

use cli::{Cli, build_transport};

#[cfg(test)]
mod tests;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match build_transport(&cli.global) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => ExitCode::from(error.exit_code()),
    }
}

// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Monitor a Sagemcom modem and reboot it after repeated connection failures.
//!
//! The crate holds the strict `daemon.toml` schema, the password loader and the
//! operator `init` command. The monitor loop and the control plane arrive in
//! later epics, so `cli::run` stops after it checks the startup inputs.

pub mod cli;
pub mod config;
pub mod ladder;
pub mod probes;

#[cfg(kani)]
mod kani;

#[cfg(test)]
mod tests;

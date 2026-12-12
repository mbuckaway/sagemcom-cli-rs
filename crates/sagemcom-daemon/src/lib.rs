// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Monitor a Sagemcom modem and reboot it after repeated connection failures.
//!
//! The crate loads the shared `config.toml`, reads the password from it, and
//! holds the operator `install`, `authorize`, `start` and `uninstall` commands,
//! the macOS Local Network grant mode, the modem-client seam, the monitor loop
//! and the shared runtime that the control plane reads.

pub mod authorize;
pub mod cli;
pub mod client;
pub mod config;
pub mod control;
pub mod daemon;
pub mod ladder;
pub mod logging;
pub mod policy;
pub mod probes;
pub mod schedule;
pub mod service;
pub mod state;

#[cfg(kani)]
mod kani;

#[cfg(test)]
mod test_util;

#[cfg(test)]
mod tests;

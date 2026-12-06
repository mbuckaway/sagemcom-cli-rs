// SPDX-License-Identifier: MIT

//! Define the command-line interface root and its TLS flags.

use std::path::PathBuf;

use clap::{Args, Parser};
use sagemcom_api::{ReqwestTransport, TransportError};

/// Parse the top-level `sagemcom` command line.
#[derive(Debug, Parser)]
#[command(name = "sagemcom", version, about)]
pub struct Cli {
    /// Hold the flags that every command shares.
    #[command(flatten)]
    pub global: GlobalArgs,
}

/// Hold the global flags that every command shares.
#[derive(Debug, Default, Args)]
pub struct GlobalArgs {
    /// Trust the certificate authority in this PEM file.
    #[arg(long, value_name = "PATH", global = true)]
    pub ca_cert: Option<PathBuf>,

    /// Disable TLS certificate verification.
    #[arg(long, global = true)]
    pub insecure: bool,
}

/// Report a command-line failure.
#[derive(Debug, thiserror::Error)]
pub enum CliError {
    /// Report that the caller used the command line incorrectly.
    #[error("{0}")]
    Usage(String),
}

impl CliError {
    /// Return the process exit code for this error.
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => USAGE_EXIT_CODE,
        }
    }
}

/// Build the HTTP transport from the global TLS flags.
///
/// # Errors
///
/// Return [`CliError::Usage`] when the transport cannot be built, which
/// includes an unreadable `--ca-cert` path and an invalid PEM.
pub fn build_transport(args: &GlobalArgs) -> Result<ReqwestTransport, CliError> {
    let mut transport = ReqwestTransport::new().map_err(CliError::from)?;
    if let Some(path) = args.ca_cert.as_deref() {
        transport = transport.with_ca_cert(path).map_err(CliError::from)?;
    }
    if args.insecure {
        transport = transport.with_insecure(true);
    }
    Ok(transport)
}

impl From<TransportError> for CliError {
    fn from(error: TransportError) -> Self {
        Self::Usage(error.to_string())
    }
}

/// Set the exit code for a usage error from the oracle (`cli.py:37`).
const USAGE_EXIT_CODE: u8 = 2;

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: MIT

//! Map a CLI failure to its process exit code and error type.
//!
//! The codes follow `DESIGN.md` §12.3 and `cli.py:37`. No error maps to code 1:
//! the oracle defines 1 as unexpected but never raises it (`PARITY.md` §4.4).
//!
//! | Code | Meaning |
//! |---:|---|
//! | 0 | success |
//! | 1 | unexpected (defined, unwired) |
//! | 2 | usage |
//! | 3 | authentication |
//! | 4 | router |
//! | 5 | network |
//! | 6 | confirmation required |
//! | 7 | not found |
//! | 8 | configuration |
//!
//! The error type is the lower snake case name that the stderr envelope
//! carries:
//!
//! | `CliError` | type | code |
//! |---|---|---:|
//! | `Usage` | `usage` | 2 |
//! | `Config` | `config` | 8 |
//! | `Api` | see below | see below |
//! | `Confirmation` | `confirmation_required` | 6 |
//! | `NotFound` | `not_found` | 7 |
//! | `Daemon` | see below | see below |
//!
//! | `ApiError` | type | code |
//! |---|---|---:|
//! | `Authentication`, `Unauthorized`, `LoginRetry`, `MaximumSessionCount` | `auth` | 3 |
//! | `AccessRestriction`, `NonWritableParameter`, `UnknownPath`, `UnsupportedHost`, `BadRequest`, `InvalidSession`, `Protocol`, `Unknown`, `Router` | `router` | 4 |
//! | `Connection`, `Timeout`, `LoginTimeout`, `Tls` | `network` | 5 |
//! | `NotSupportedInRest` | `usage` | 2 |
//!
//! The oracle emits `auth` for an `AuthError` and `router` for an `XmoError`
//! (`cli.py:215-220`).
//!
//! A command-line usage failure carries `usage`. `InvalidSession` and
//! `Protocol` are router faults in `DESIGN.md` §12.3; they map to 4 because a
//! router reply caused them, not a rejected credential or a failed connection.

use sagemcom_api::ApiError;

use crate::cli::CliError;
use crate::daemon_client::DaemonError;

/// Report an unexpected failure (`cli.py:37`). No error maps to this code.
pub const EXIT_UNEXPECTED: u8 = 1;
/// Report a usage failure (`cli.py:37`).
pub const EXIT_USAGE: u8 = 2;
/// Report an authentication failure (`cli.py:37`).
pub const EXIT_AUTHENTICATION: u8 = 3;
/// Report a router failure (`cli.py:37`).
pub const EXIT_ROUTER: u8 = 4;
/// Report a network failure (`cli.py:37`).
pub const EXIT_NETWORK: u8 = 5;
/// Report that a destructive action needs confirmation (`cli.py:37`).
pub const EXIT_CONFIRM: u8 = 6;
/// Report that a named entity does not exist (`cli.py:37`).
pub const EXIT_NOT_FOUND: u8 = 7;
/// Report that the configuration cannot be loaded or validated.
pub const EXIT_CONFIG: u8 = 8;

/// Return the process exit code for one CLI error.
#[must_use]
pub fn exit_code(error: &CliError) -> u8 {
    match error {
        CliError::Usage(_) => EXIT_USAGE,
        CliError::Config(_) => EXIT_CONFIG,
        CliError::Api(error) => api_class(error).0,
        CliError::Confirmation { .. } => EXIT_CONFIRM,
        CliError::NotFound { .. } => EXIT_NOT_FOUND,
        CliError::Daemon(error) => daemon_class(error).0,
    }
}

/// Return the lower snake case type string for one CLI error.
#[must_use]
pub fn error_type(error: &CliError) -> &'static str {
    match error {
        CliError::Usage(_) => "usage",
        CliError::Config(_) => "config",
        CliError::Api(error) => api_class(error).1,
        CliError::Confirmation { .. } => "confirmation_required",
        CliError::NotFound { .. } => "not_found",
        CliError::Daemon(error) => daemon_class(error).1,
    }
}

/// Return the exit code and type string for one daemon error.
///
/// A 400 is a usage failure with the daemon's own type (`validation`); every
/// other status is a router failure with the daemon's type. An unreachable
/// socket is a network failure. A missing socket path is a configuration
/// failure, and a malformed body is an internal router failure
/// (`DESIGN.md` §12.3).
fn daemon_class(error: &DaemonError) -> (u8, &'static str) {
    match error {
        DaemonError::Transport(_) => (EXIT_NETWORK, "network"),
        DaemonError::Response {
            status: 400, kind, ..
        } => (EXIT_USAGE, kind.as_str()),
        DaemonError::Response { kind, .. } => (EXIT_ROUTER, kind.as_str()),
        DaemonError::Malformed => (EXIT_ROUTER, "internal"),
        DaemonError::SocketPathMissing => (EXIT_CONFIG, "config"),
    }
}

/// Return the exit code and type string for one API error.
///
/// The oracle emits `auth` for an `AuthError` and `router` for an `XmoError`
/// (`cli.py:215-220`).
fn api_class(error: &ApiError) -> (u8, &'static str) {
    match error {
        ApiError::NotSupportedInRest(_) => (EXIT_USAGE, "usage"),
        ApiError::Authentication(_)
        | ApiError::Unauthorized(_)
        | ApiError::LoginRetry(_)
        | ApiError::MaximumSessionCount => (EXIT_AUTHENTICATION, "auth"),
        ApiError::Connection(_) | ApiError::Timeout | ApiError::LoginTimeout | ApiError::Tls(_) => {
            (EXIT_NETWORK, "network")
        }
        ApiError::Unknown(_)
        | ApiError::Router(_)
        | ApiError::AccessRestriction(_)
        | ApiError::NonWritableParameter(_)
        | ApiError::UnknownPath(_)
        | ApiError::UnsupportedHost(_)
        | ApiError::BadRequest(_)
        | ApiError::InvalidSession(_)
        | ApiError::Protocol(_) => (EXIT_ROUTER, "router"),
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: MIT

//! Map a CLI failure to its process exit code and error type.
//!
//! The codes follow `DESIGN.md` §12.3 and `cli.py:37`. No error maps to code 1:
//! the oracle defines 1 as unexpected but never raises it (`PARITY.md` §4.4).
//!
//! | Code | Meaning |
//! |---:|---|
//! | 0 | success |
//! | 2 | usage |
//! | 3 | authentication |
//! | 4 | router |
//! | 5 | network |
//!
//! The error type is the lower snake case name that the stderr envelope
//! carries:
//!
//! | `ApiError` | type | code |
//! |---|---|---:|
//! | `Authentication`, `Unauthorized`, `LoginRetry`, `MaximumSessionCount` | `authentication` | 3 |
//! | `AccessRestriction`, `NonWritableParameter`, `UnknownPath`, `UnsupportedHost`, `BadRequest`, `InvalidSession`, `Protocol` | `router` | 4 |
//! | `Unknown` | `unknown` | 4 |
//! | `Connection`, `Timeout`, `LoginTimeout`, `Tls` | `network` | 5 |
//! | `NotSupportedInRest` | `usage` | 2 |
//!
//! A command-line usage failure carries `usage`. `InvalidSession` and
//! `Protocol` are router faults that `DESIGN.md` §12.3 does not list; they map
//! to 4 because a router reply caused them, not a rejected credential or a
//! failed connection.

use sagemcom_api::ApiError;

use crate::cli::CliError;

/// Report a usage failure (`cli.py:37`).
pub const EXIT_USAGE: u8 = 2;
/// Report an authentication failure (`cli.py:37`).
pub const EXIT_AUTHENTICATION: u8 = 3;
/// Report a router failure (`cli.py:37`).
pub const EXIT_ROUTER: u8 = 4;
/// Report a network failure (`cli.py:37`).
pub const EXIT_NETWORK: u8 = 5;

/// Return the process exit code for one CLI error.
#[must_use]
pub fn exit_code(error: &CliError) -> u8 {
    match error {
        CliError::Usage(_) => EXIT_USAGE,
        CliError::Api(error) => api_code(error),
    }
}

/// Return the lower snake case type string for one CLI error.
#[must_use]
pub fn error_type(error: &CliError) -> &'static str {
    match error {
        CliError::Usage(_) => "usage",
        CliError::Api(error) => api_type(error),
    }
}

/// Return the exit code for one API error.
fn api_code(error: &ApiError) -> u8 {
    match error {
        ApiError::NotSupportedInRest(_) => EXIT_USAGE,
        ApiError::Authentication(_)
        | ApiError::Unauthorized(_)
        | ApiError::LoginRetry(_)
        | ApiError::MaximumSessionCount => EXIT_AUTHENTICATION,
        ApiError::Connection(_) | ApiError::Timeout | ApiError::LoginTimeout | ApiError::Tls(_) => {
            EXIT_NETWORK
        }
        ApiError::AccessRestriction(_)
        | ApiError::NonWritableParameter(_)
        | ApiError::UnknownPath(_)
        | ApiError::UnsupportedHost(_)
        | ApiError::BadRequest(_)
        | ApiError::InvalidSession(_)
        | ApiError::Protocol(_)
        | ApiError::Unknown(_) => EXIT_ROUTER,
    }
}

/// Return the type string for one API error.
fn api_type(error: &ApiError) -> &'static str {
    match error {
        ApiError::NotSupportedInRest(_) => "usage",
        ApiError::Authentication(_)
        | ApiError::Unauthorized(_)
        | ApiError::LoginRetry(_)
        | ApiError::MaximumSessionCount => "authentication",
        ApiError::Connection(_) | ApiError::Timeout | ApiError::LoginTimeout | ApiError::Tls(_) => {
            "network"
        }
        ApiError::Unknown(_) => "unknown",
        ApiError::AccessRestriction(_)
        | ApiError::NonWritableParameter(_)
        | ApiError::UnknownPath(_)
        | ApiError::UnsupportedHost(_)
        | ApiError::BadRequest(_)
        | ApiError::InvalidSession(_)
        | ApiError::Protocol(_) => "router",
    }
}

#[cfg(test)]
mod tests;

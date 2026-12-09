// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Expose the daemon control-plane client to the tests and the binary.
//!
//! The command tree lives in the binary. This library exists so that an
//! integration test can build the client over a temporary Unix socket.

pub mod daemon_client;

// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![doc = include_str!("../README.md")]

mod action;
// Keep `auth` public: the CLI test harness imports `sagemcom_api::auth::…`.
pub mod auth;
mod client;
mod errors;
mod models;
mod rate_limit;
mod retry;
mod session;
mod transport;

pub use action::{Action, ActionOutcome, WireError};
pub use auth::{API_ENDPOINT, EncryptionMethod, auth_key_sha512, credential_sha512, sha512_hex};
pub use client::{
    Client, ClientConfig, DEFAULT_MIN_REQUEST_INTERVAL, NonceSource, RandNonceSource,
    decamelize_action_value,
};
pub use errors::{ApiError, RouterError};
pub use models::{
    Device, DeviceInfo, PortMapping, SpeedTestResult, WanIpv4Address, WanIpv6Address,
    WanIpv6Prefix, WanStats, WanStatus,
};
pub use session::{ApiMode, SessionState};
pub use transport::{
    BoxFuture, HttpRequest, HttpResponse, ReqwestTransport, Transport, TransportError,
};

#[cfg(test)]
mod tests;

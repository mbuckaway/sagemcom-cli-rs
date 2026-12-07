// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

//! Provide a typed async client for the Sagemcom F@st modem web API.

mod action;
// Keep `auth` public: the CLI test harness imports `sagemcom_api::auth::…`.
pub mod auth;
mod client;
mod errors;
mod models;
mod retry;
mod session;
mod transport;

pub use action::{Action, ActionOutcome, Envelope, EnvelopeBody, WireAction, WireError};
pub use auth::{API_ENDPOINT, EncryptionMethod, auth_key_sha512, credential_sha512, sha512_hex};
pub use client::{Client, ClientConfig, NonceSource, RandNonceSource};
pub use errors::{ApiError, from_error_description, from_legacy_status, from_transport};
pub use models::{
    Device, DeviceInfo, PortMapping, SpeedTestResult, WanIpv4Address, WanIpv6Address,
    WanIpv6Prefix, WanStats, WanStatus,
};
pub use session::{ApiMode, CookieMap, Session};
pub use transport::{
    BoxFuture, HttpRequest, HttpResponse, ReqwestTransport, Transport, TransportError,
};

#[cfg(test)]
mod tests;

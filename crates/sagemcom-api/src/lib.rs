// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

//! Provide a typed async client for the Sagemcom F@st modem web API.

pub mod auth;
pub mod transport;

pub use auth::{API_ENDPOINT, auth_key_sha512, credential_sha512, sha512_hex};
pub use transport::{
    BoxFuture, Envelope, EnvelopeBody, HttpRequest, HttpResponse, ReqwestTransport, Transport,
    TransportError, WireAction,
};

#[cfg(test)]
mod tests;

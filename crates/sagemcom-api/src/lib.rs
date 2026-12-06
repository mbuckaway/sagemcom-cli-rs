// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

//! Provide a typed async client for the Sagemcom F@st modem web API.

pub mod transport;

pub use transport::{
    BoxFuture, HttpRequest, HttpResponse, ReqwestTransport, Transport, TransportError,
};

#[cfg(test)]
mod tests;

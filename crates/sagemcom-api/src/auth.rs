// SPDX-License-Identifier: MIT

//! Provide the SHA512 digests of the legacy authentication scheme.

use sha2::{Digest, Sha512};

/// Set the legacy JSON request endpoint (`const.py:3`).
pub const API_ENDPOINT: &str = "/cgi/json-req";

/// Set the API client nonce upper bound, which is exclusive (`client.py:151-153`).
const API_NONCE_UPPER: u64 = 500_000;

/// Set the saltrouter client nonce upper bound, which is exclusive (`sr_client.py:195`).
const SALTROUTER_NONCE_UPPER: u64 = 4_294_967_296;

/// Return the exclusive upper bound of the client nonce.
///
/// The API draws `randrange(0, 500000)` (`client.py:151-153`); the saltrouter
/// compat mode draws `randint(0, UINT_MAX)` inclusive (`sr_client.py:195`).
#[must_use]
pub fn nonce_upper(saltrouter: bool) -> u64 {
    if saltrouter {
        SALTROUTER_NONCE_UPPER
    } else {
        API_NONCE_UPPER
    }
}

/// Return the next request id under the selected policy.
///
/// Both policies pre-increment from -1. The API mode only saturates at the
/// `i64` maximum; the saltrouter compat mode returns `1` when the next value
/// would exceed the 32-bit maximum (`client.py:155-157`;
/// `sr_client.py:191-194`).
#[must_use]
pub fn next_request_id(current: i64, saltrouter: bool) -> i64 {
    let next = current.saturating_add(1);
    if saltrouter && next > i64::from(u32::MAX) {
        1
    } else {
        next
    }
}

/// Return the lowercase hexadecimal SHA512 digest of `input`.
#[must_use]
pub fn sha512_hex(input: &str) -> String {
    let digest = Sha512::digest(input.as_bytes());
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push(hex_digit(byte >> 4));
        hex.push(hex_digit(byte & 0x0f));
    }
    hex
}

/// Return `sha512("{user}:{server_nonce}:{password_hash}")` as lowercase hex.
#[must_use]
pub fn credential_sha512(user: &str, server_nonce: &str, password_hash: &str) -> String {
    sha512_hex(&format!("{user}:{server_nonce}:{password_hash}"))
}

/// Return the legacy auth key as lowercase hex.
///
/// The oracle hashes the literal token `JSON` and the endpoint, never the
/// request payload (`client.py:193-196`).
#[must_use]
pub fn auth_key_sha512(credential: &str, request_id: i64, cnonce: u64) -> String {
    sha512_hex(&format!(
        "{credential}:{request_id}:{cnonce}:JSON:{API_ENDPOINT}"
    ))
}

/// Return the lowercase hexadecimal digit for a nibble.
fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        _ => char::from(b'a' + (nibble - 10)),
    }
}

#[cfg(test)]
mod tests;

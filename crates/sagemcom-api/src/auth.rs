// SPDX-License-Identifier: MIT

//! Provide the SHA512 digests of the legacy authentication scheme.

use sha2::{Digest, Sha512};

/// Set the legacy JSON request endpoint (`const.py:3`).
pub const API_ENDPOINT: &str = "/cgi/json-req";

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
pub fn auth_key_sha512(credential: &str, request_id: i64, cnonce: u32) -> String {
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

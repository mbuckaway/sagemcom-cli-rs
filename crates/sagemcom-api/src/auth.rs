// SPDX-License-Identifier: MIT

//! Provide the legacy authentication digests and their method dispatch.

use md5::Md5;
use sha2::{Digest, Sha512};

/// Set the legacy JSON request endpoint (`const.py:3`).
pub const API_ENDPOINT: &str = "/cgi/json-req";

/// Set the legacy encryption methods (`enums.py:6-14`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EncryptionMethod {
    /// MD5 of the password, the credential and the auth key.
    Md5,
    /// MD5 with the hard-coded `0` field and the request cnonce.
    Md5Nonce,
    /// SHA512 of the password, the credential and the auth key.
    Sha512,
    /// No hash: the composed value passes through unchanged.
    None,
}

/// Set the API client nonce upper bound, which is exclusive (`client.py:151-153`).
const API_NONCE_UPPER: u64 = 500_000;

/// Set the saltrouter client nonce upper bound, which is exclusive (`sr_client.py:195`).
const SALTROUTER_NONCE_UPPER: u64 = 4_294_967_296;

/// Return the exclusive upper bound of the client nonce.
///
/// The API draws `randrange(0, 500000)` (`client.py:151-153`); the saltrouter
/// compat mode draws `randint(0, UINT_MAX)` inclusive (`sr_client.py:195`).
#[must_use]
pub(crate) fn nonce_upper(saltrouter: bool) -> u64 {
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
pub(crate) fn next_request_id(current: i64, saltrouter: bool) -> i64 {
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
    hex_encode(Sha512::digest(input.as_bytes()).as_slice())
}

/// Return the lowercase hexadecimal MD5 digest of `input`.
#[must_use]
pub(crate) fn digest_md5(input: &str) -> String {
    hex_encode(Md5::digest(input.as_bytes()).as_slice())
}

/// Return the `MD5_NONCE` value for the cnonce carried by the request.
///
/// The oracle's `__generate_hash` ignores its input for this method and always
/// returns this value, so the credential and the auth key are equal
/// (`client.py:159-197`). The `0` field is hard-coded, not the request id.
#[must_use]
pub(crate) fn digest_md5_nonce(user: &str, password: &str, cnonce: u64) -> String {
    let password_hash = digest_md5(password);
    let inner = digest_md5(&format!("{user}::{password_hash}"));
    digest_md5(&format!("{inner}:0:{cnonce}:JSON:{API_ENDPOINT}"))
}

/// Return the `NONE` value, which is the composed input unchanged.
///
/// The oracle's passthrough performs no hash (`client.py:184-187`), so this
/// helper exists to make the dispatch arm explicit and testable. It takes the
/// composed string by value, because it is already an owned allocation.
#[must_use]
pub(crate) fn digest_none(value: String) -> String {
    value
}

/// Return the auth key for one legacy encryption method.
///
/// `Md5` and `Md5Nonce` follow `client.py:159-197`; `Sha512` reuses the
/// existing digest helpers; `None` returns the fully composed string, which is
/// what the oracle's passthrough produces (`client.py:184-187`).
#[must_use]
#[expect(
    clippy::too_many_arguments,
    reason = "the dispatch mirrors the oracle's argument tuple, which every \
              request needs at once"
)]
pub(crate) fn auth_key(
    method: EncryptionMethod,
    user: &str,
    password: &str,
    server_nonce: &str,
    request_id: i64,
    cnonce: u64,
) -> String {
    match method {
        EncryptionMethod::Md5 => {
            let password_hash = digest_md5(password);
            let credential = digest_md5(&format!("{user}:{server_nonce}:{password_hash}"));
            digest_md5(&format!(
                "{credential}:{request_id}:{cnonce}:JSON:{API_ENDPOINT}"
            ))
        }
        EncryptionMethod::Md5Nonce => digest_md5_nonce(user, password, cnonce),
        EncryptionMethod::Sha512 => {
            let password_hash = sha512_hex(password);
            let credential = credential_sha512(user, server_nonce, &password_hash);
            auth_key_sha512(&credential, request_id, cnonce)
        }
        EncryptionMethod::None => digest_none(format!(
            "{user}:{server_nonce}:{password}:{request_id}:{cnonce}:JSON:{API_ENDPOINT}"
        )),
    }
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

/// Return the lowercase hexadecimal encoding of `bytes`.
fn hex_encode(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push(hex_digit(byte >> 4));
        hex.push(hex_digit(byte & 0x0f));
    }
    hex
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

// SPDX-License-Identifier: MIT

//! Drive the built `sagemcom` binary through the walking-skeleton read.
//!
//! The test starts the in-process fake modem on loopback, runs the real
//! transport and the real digest code, and checks the recorded envelope.

#[expect(
    dead_code,
    unreachable_pub,
    reason = "the walking-skeleton tests use part of the shared fake modem surface"
)]
mod support;

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use sagemcom_api::auth::{auth_key_sha512, credential_sha512, sha512_hex};
use sagemcom_config::{Config, HiddenString, template};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use support::{FakeModem, Fixture, REQUEST_PATH};

/// Set the test-only credential that reaches the binary through the environment.
const TEST_CREDENTIAL: &str = "fixture-input"; // ggignore — non-secret test fixture

/// Set the exclusive upper bound of the client nonce (`client.py:151`).
const NONCE_UPPER_LIMIT: u64 = 500_000;

/// Set the xpath that the walking skeleton reads.
const XPATH: &str = "Device/DeviceInfo/SerialNumber";

/// Read the server nonce that the login fixture returns.
fn fixture_nonce(fixture: Fixture) -> Result<String, Box<dyn std::error::Error>> {
    let value: Value = serde_json::from_str(fixture.body())?;
    value
        .pointer("/reply/actions/0/callbacks/0/parameters/nonce")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "the login fixture has no server nonce".into())
}

/// Return the integer at one JSON pointer.
fn i64_at(value: &Value, pointer: &str) -> Option<i64> {
    value.pointer(pointer).and_then(Value::as_i64)
}

/// Return the string at one JSON pointer.
fn str_at<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value.pointer(pointer).and_then(Value::as_str)
}

/// Return whether the text is a 128-character lowercase hexadecimal SHA-512.
fn is_lower_hex_sha512(text: &str) -> bool {
    text.len() == 128
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

/// Return the cnonce of one recorded envelope.
fn cnonce_of(request: &Value) -> Result<u64, String> {
    request
        .pointer("/request/cnonce")
        .and_then(Value::as_u64)
        .ok_or_else(|| "the envelope has no cnonce".to_owned())
}

/// Return the priority flag of one recorded envelope.
fn priority_of(request: &Value) -> Option<bool> {
    request
        .pointer("/request/priority")
        .and_then(Value::as_bool)
}

/// Recompute the auth key of one recorded envelope from its own fields.
fn recompute_auth_key(
    request: &Value,
    server_nonce: &str,
    password: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let request_id =
        i64_at(request, "/request/id").ok_or_else(|| "the envelope has no id".to_owned())?;
    let cnonce = cnonce_of(request)?;
    let password_hash = sha512_hex(password);
    let credential = credential_sha512("admin", server_nonce, &password_hash);
    Ok(auth_key_sha512(&credential, request_id, cnonce))
}

/// Check one recorded `logIn` envelope.
fn assert_login_envelope(
    login: &support::RecordedRequest,
) -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(i64_at(&login.request, "/request/id"), Some(0));
    assert_eq!(i64_at(&login.request, "/request/session-id"), Some(0));
    assert_eq!(priority_of(&login.request), Some(true));
    assert!(cnonce_of(&login.request)? < NONCE_UPPER_LIMIT);
    let auth_key = str_at(&login.request, "/request/auth-key")
        .ok_or_else(|| "the logIn envelope has no auth-key".to_owned())?;
    assert!(is_lower_hex_sha512(auth_key));
    assert_eq!(
        recompute_auth_key(&login.request, "", TEST_CREDENTIAL)?,
        auth_key
    );
    Ok(())
}

/// Check one recorded `getValue` envelope.
fn assert_get_value_envelope(
    get: &support::RecordedRequest,
    server_nonce: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(i64_at(&get.request, "/request/id"), Some(1));
    assert_eq!(i64_at(&get.request, "/request/session-id"), Some(12345));
    assert_eq!(priority_of(&get.request), Some(false));
    assert!(cnonce_of(&get.request)? < NONCE_UPPER_LIMIT);
    let auth_key = str_at(&get.request, "/request/auth-key")
        .ok_or_else(|| "the getValue envelope has no auth-key".to_owned())?;
    assert!(is_lower_hex_sha512(auth_key));
    assert_eq!(
        recompute_auth_key(&get.request, server_nonce, TEST_CREDENTIAL)?,
        auth_key
    );
    Ok(())
}

/// Run the built binary against one fake modem.
async fn run_binary(modem: &FakeModem) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    let url = modem.url();
    let dir = tempfile::TempDir::new()?;
    let mut config = Config::default();
    "192.0.2.1".clone_into(&mut config.modem.host);
    "admin".clone_into(&mut config.modem.user);
    config.modem.password = HiddenString::from(TEST_CREDENTIAL);
    config.connection.min_request_interval_ms = 0;
    config.control.socket_path = dir
        .path()
        .join("daemon.sock")
        .to_string_lossy()
        .into_owned();
    let config_path = dir.path().join(template::FILE_NAME);
    sagemcom_config::save::write_atomic(&config_path, template::render(&config).as_bytes())?;
    std::fs::set_permissions(&config_path, std::fs::Permissions::from_mode(0o600))?;
    let config_text = config_path.to_string_lossy().into_owned();
    Ok(tokio::task::spawn_blocking(move || {
        Command::new(env!("CARGO_BIN_EXE_sagemcom"))
            .env_clear()
            .args([
                "--config",
                config_text.as_str(),
                "--host",
                url.as_str(),
                "--user",
                "admin",
                "--output",
                "json",
                "get",
                XPATH,
            ])
            .output()
    })
    .await??)
}

#[tokio::test]
async fn walking_skeleton_get_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let server_nonce = fixture_nonce(Fixture::LoginSuccess)?;

    // Act
    let output = run_binary(&modem).await?;
    let recorded = modem.recording().await;

    // Assert
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout.as_slice(), b"\"UP\"\n");
    assert_eq!(output.stderr.as_slice(), b"");
    assert_eq!(recorded.len(), 2);
    let login = recorded
        .first()
        .ok_or_else(|| "the fake modem recorded no logIn".to_owned())?;
    let get = recorded
        .get(1)
        .ok_or_else(|| "the fake modem recorded no getValue".to_owned())?;
    assert_eq!(login.method, "logIn");
    assert_eq!(get.method, "getValue");
    assert_eq!(login.action_count, 1);
    assert_eq!(get.action_count, 1);
    assert_eq!(get.xpath.as_deref(), Some(XPATH));
    assert_login_envelope(login)?;
    assert_get_value_envelope(get, &server_nonce)?;
    Ok(())
}

/// Hold one raw HTTP reply.
struct Reply {
    /// Set the numeric HTTP status.
    status: u16,
    /// Hold the raw reply body.
    body: Vec<u8>,
}

/// Build one `getValue` envelope with a caller-supplied auth key.
fn get_value_envelope(auth_key: &str, cnonce: u64) -> Value {
    serde_json::json!({
        "request": {
            "id": 1,
            "session-id": 12345,
            "priority": false,
            "actions": [{
                "id": 0,
                "method": "getValue",
                "xpath": XPATH,
                "options": {}
            }],
            "cnonce": cnonce,
            "auth-key": auth_key
        }
    })
}

/// Change exactly one nibble of the auth key.
fn flip_one_nibble(auth_key: &str) -> Option<String> {
    let mut characters = auth_key.chars();
    let first = characters.next()?;
    let replacement = if first == '0' { '1' } else { '0' };
    Some(format!("{replacement}{}", characters.as_str()))
}

/// Percent-encode one form component the way the transport does.
fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            b' ' => encoded.push('+'),
            _ => {
                encoded.push('%');
                encoded.push(hex_digit(byte >> 4));
                encoded.push(hex_digit(byte & 0x0f));
            }
        }
    }
    encoded
}

/// Return the upper-case hexadecimal digit for a nibble.
fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        _ => char::from(b'A' + (nibble - 10)),
    }
}

/// Send one form POST and read the whole reply.
async fn post_form(url: &str, envelope: &Value) -> Result<Reply, Box<dyn std::error::Error>> {
    let address = url
        .strip_prefix("http://")
        .ok_or_else(|| "the URL has no http prefix".to_owned())?;
    let mut stream = TcpStream::connect(address).await?;
    let body = format!("req={}", percent_encode(&envelope.to_string()));
    let request = format!(
        "POST {REQUEST_PATH} HTTP/1.1\r\n\
         Host: {address}\r\n\
         Content-Type: application/x-www-form-urlencoded\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         \r\n\
         {body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await?;
    parse_reply(&raw)
}

/// Split one raw HTTP reply into its status and body.
fn parse_reply(raw: &[u8]) -> Result<Reply, Box<dyn std::error::Error>> {
    let boundary = b"\r\n\r\n";
    let position = raw
        .windows(boundary.len())
        .position(|window| window == boundary)
        .ok_or_else(|| "the reply has no header boundary".to_owned())?;
    let head = raw
        .get(..position)
        .ok_or_else(|| "the reply head is missing".to_owned())?;
    let body = raw
        .get(position + boundary.len()..)
        .ok_or_else(|| "the reply body is missing".to_owned())?;
    let head = std::str::from_utf8(head)?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split(' ').nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "the reply status is missing".to_owned())?;
    Ok(Reply {
        status,
        body: body.to_vec(),
    })
}

#[tokio::test]
async fn walking_skeleton_fails_on_digest_drift() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut modem = FakeModem::start().await?;
    modem.require_valid_auth_key("admin", TEST_CREDENTIAL);
    let url = modem.url();
    let server_nonce = fixture_nonce(Fixture::LoginSuccess)?;
    let password_hash = sha512_hex(TEST_CREDENTIAL);
    let credential = credential_sha512("admin", &server_nonce, &password_hash);
    let cnonce = 424_242;
    let auth_key = auth_key_sha512(&credential, 1, cnonce);
    let correct = get_value_envelope(&auth_key, cnonce);
    let drifted_key =
        flip_one_nibble(&auth_key).ok_or_else(|| "the auth key has no first nibble".to_owned())?;
    let drifted = get_value_envelope(&drifted_key, cnonce);

    // Act
    let accepted = post_form(&url, &correct).await?;
    let rejected = post_form(&url, &drifted).await?;

    // Assert
    assert_eq!(accepted.status, 200);
    assert_eq!(
        accepted.body.as_slice(),
        Fixture::XpathValue.body().as_bytes()
    );
    assert_eq!(rejected.status, 401);
    assert_eq!(rejected.body.as_slice(), b"");
    Ok(())
}

// SPDX-License-Identifier: MIT

//! Prove the in-process fake modem records requests and each failure mode.

pub mod support;

use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use support::{FakeModem, Fixture, Mode, REQUEST_PATH};

/// Set the client-side bound for a mode that never replies.
const TIMEOUT: Duration = Duration::from_millis(50);

/// Hold one raw HTTP reply.
struct Reply {
    /// Set the numeric HTTP status.
    status: u16,
    /// Hold the raw reply body.
    body: Vec<u8>,
}

/// Build one `getValue` envelope with a hand-written action.
fn get_value_body(xpath: &str) -> String {
    request_body(&json!({
        "request": {
            "id": 7,
            "session-id": 12345,
            "priority": false,
            "actions": [{
                "id": 0,
                "method": "getValue",
                "xpath": xpath,
                "options": {}
            }],
            "cnonce": 42,
            "auth-key": "deadbeef"
        }
    }))
}

/// Build one `getValue` envelope whose action carries no xpath.
fn get_value_body_without_xpath() -> String {
    request_body(&json!({
        "request": {
            "id": 8,
            "session-id": 12345,
            "priority": false,
            "actions": [{
                "id": 0,
                "method": "getValue",
                "options": {}
            }],
            "cnonce": 42,
            "auth-key": "deadbeef"
        }
    }))
}

/// Build one `getValue` envelope with one action per xpath.
fn get_value_batch_body(xpaths: &[&str]) -> String {
    let actions: Vec<Value> = xpaths
        .iter()
        .enumerate()
        .map(|(id, xpath)| {
            json!({
                "id": id,
                "method": "getValue",
                "xpath": xpath,
                "options": {}
            })
        })
        .collect();
    request_body(&json!({
        "request": {
            "id": 9,
            "session-id": 12345,
            "priority": false,
            "actions": actions,
            "cnonce": 42,
            "auth-key": "deadbeef"
        }
    }))
}

/// Build one envelope whose second action is a write.
fn get_value_then_set_value_body() -> String {
    request_body(&json!({
        "request": {
            "id": 10,
            "session-id": 12345,
            "priority": false,
            "actions": [
                {
                    "id": 0,
                    "method": "getValue",
                    "xpath": "Device/DeviceInfo",
                    "options": {}
                },
                {
                    "id": 1,
                    "method": "setValue",
                    "xpath": "Device/DeviceInfo/SerialNumber",
                    "parameters": {"value": "pwned"}
                }
            ],
            "cnonce": 42,
            "auth-key": "deadbeef"
        }
    }))
}

/// Build one `logIn` envelope with a hand-written action.
fn login_body() -> String {
    request_body(&json!({
        "request": {
            "id": 1,
            "session-id": -1,
            "priority": true,
            "actions": [{
                "id": 0,
                "method": "logIn",
                "parameters": {"user": "ad min"}
            }],
            "cnonce": 42,
            "auth-key": "deadbeef"
        }
    }))
}

/// Build one `logOut` envelope with a hand-written action.
fn logout_body() -> String {
    request_body(&json!({
        "request": {
            "id": 2,
            "session-id": 12345,
            "priority": false,
            "actions": [{"id": 0, "method": "logOut"}],
            "cnonce": 42,
            "auth-key": "deadbeef"
        }
    }))
}

/// Build one envelope with an unrecognised action method.
fn unknown_body() -> String {
    request_body(&json!({
        "request": {
            "id": 3,
            "session-id": 12345,
            "priority": false,
            "actions": [{"id": 0, "method": "bogusMethod"}],
            "cnonce": 42,
            "auth-key": "deadbeef"
        }
    }))
}

/// Build one envelope from an explicit action array.
fn write_envelope(actions: &Value) -> String {
    request_body(&json!({
        "request": {
            "id": 11,
            "session-id": 12345,
            "priority": false,
            "actions": actions,
            "cnonce": 42,
            "auth-key": "deadbeef"
        }
    }))
}

/// Build one envelope with one write action.
fn one_write_body(method: &str, xpath: &str) -> String {
    write_envelope(&json!([{"id": 0, "method": method, "xpath": xpath}]))
}

/// Percent-encode the JSON and wrap it in the single `req` form field.
fn request_body(envelope: &Value) -> String {
    format!("req={}", percent_encode(&envelope.to_string()))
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

/// Return the loopback address of a fake modem URL.
fn address_of(url: &str) -> Result<&str, std::io::Error> {
    url.strip_prefix("http://")
        .ok_or_else(|| invalid_data("the URL has no http prefix"))
}

/// Build one invalid-data I/O error.
fn invalid_data(message: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message)
}

/// Send one form POST and read the whole reply.
async fn post(url: &str, body: &str) -> Result<Reply, Box<dyn std::error::Error>> {
    let address = address_of(url)?;
    let mut stream = TcpStream::connect(address).await?;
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
    Ok(parse_reply(&raw)?)
}

/// Split one raw HTTP reply into its status and body.
fn parse_reply(raw: &[u8]) -> Result<Reply, std::io::Error> {
    let boundary = b"\r\n\r\n";
    let position = raw
        .windows(boundary.len())
        .position(|window| window == boundary)
        .ok_or_else(|| invalid_data("the reply has no header boundary"))?;
    let head = raw
        .get(..position)
        .ok_or_else(|| invalid_data("the reply head is missing"))?;
    let body = raw
        .get(position + boundary.len()..)
        .ok_or_else(|| invalid_data("the reply body is missing"))?;
    let head =
        std::str::from_utf8(head).map_err(|_| invalid_data("the reply head is not UTF-8"))?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split(' ').nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| invalid_data("the reply status is missing"))?;
    Ok(Reply {
        status,
        body: body.to_vec(),
    })
}

#[tokio::test]
async fn test_fake_modem_start_records_get_value_request() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();
    let body = get_value_body("Device/WiFi/Radios/Radio%5B%40uid%3D%271%27%5D/Status");

    // Act
    let reply = post(&url, &body).await?;
    let recorded = modem.recording().await;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body.as_slice(), Fixture::XpathValue.body().as_bytes());
    assert!(modem.url().starts_with("http://127.0.0.1:"));
    assert_eq!(recorded.len(), 1);
    assert_eq!(
        recorded.first().map(|request| request.method.as_str()),
        Some("getValue")
    );
    assert_eq!(
        recorded
            .first()
            .and_then(|request| request.xpath.as_deref()),
        Some("Device/WiFi/Radios/Radio[@uid='1']/Status")
    );
    assert_eq!(
        recorded.first().map(|request| request.action_count),
        Some(1)
    );
    assert_eq!(
        recorded
            .first()
            .and_then(|request| request.request.pointer("/request/id"))
            .and_then(Value::as_i64),
        Some(7)
    );
    assert_eq!(
        recorded
            .first()
            .and_then(|request| request.request.pointer("/request/priority"))
            .and_then(Value::as_bool),
        Some(false)
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_login_returns_the_login_success_fixture()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();

    // Act
    let reply = post(&url, &login_body()).await?;
    let recorded = modem.recording().await;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.body.as_slice(),
        Fixture::LoginSuccess.body().as_bytes()
    );
    assert_eq!(
        recorded.first().map(|request| request.method.as_str()),
        Some("logIn")
    );
    assert_eq!(
        recorded
            .first()
            .and_then(|request| request.xpath.as_deref()),
        None
    );
    assert_eq!(
        recorded
            .first()
            .and_then(|request| request
                .request
                .pointer("/request/actions/0/parameters/user"))
            .and_then(Value::as_str),
        Some("ad min")
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_logout_returns_the_logged_out_reply()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();

    // Act
    let reply = post(&url, &logout_body()).await?;
    let recorded = modem.recording().await;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body.as_slice(), Fixture::LoggedOut.body().as_bytes());
    assert_eq!(
        recorded.first().map(|request| request.method.as_str()),
        Some("logOut")
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_unknown_method_returns_bad_request()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();

    // Act
    let reply = post(&url, &unknown_body()).await?;
    let recorded = modem.recording().await;

    // Assert
    assert_eq!(reply.status, 400);
    assert_eq!(
        recorded.first().map(|request| request.method.as_str()),
        Some("bogusMethod")
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_refused_stops_the_listener() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut modem = FakeModem::start().await?;
    let address = address_of(&modem.url())?.to_owned();
    modem.set_mode(Mode::Refused);
    tokio::task::yield_now().await;

    // Act
    let kind = TcpStream::connect(address)
        .await
        .err()
        .map(|error| error.kind());

    // Assert
    assert_eq!(kind, Some(std::io::ErrorKind::ConnectionRefused));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn test_fake_modem_timeout_holds_the_request() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut modem = FakeModem::start().await?;
    modem.set_mode(Mode::Timeout);
    let url = modem.url();
    let body = get_value_body("Device/WiFi/Status");
    let mut request = Box::pin(post(&url, &body));

    // Act
    let early = tokio::time::timeout(TIMEOUT / 2, &mut request).await;

    // Assert
    assert_eq!(
        early.err().map(drop),
        Some(()),
        "the fake modem replied inside the early window instead of holding the request"
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_status500_returns_500() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut modem = FakeModem::start().await?;
    modem.set_mode(Mode::Status500);
    let url = modem.url();

    // Act
    let reply = post(&url, &get_value_body("Device/WiFi/Status")).await?;

    // Assert
    assert_eq!(reply.status, 500);
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_invalid_json_returns_not_json() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut modem = FakeModem::start().await?;
    modem.set_mode(Mode::InvalidJson);
    let url = modem.url();

    // Act
    let reply = post(&url, &get_value_body("Device/WiFi/Status")).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body.as_slice(), b"not json");
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_non_utf8_returns_a_0xff_byte() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut modem = FakeModem::start().await?;
    modem.set_mode(Mode::NonUtf8);
    let url = modem.url();

    // Act
    let reply = post(&url, &get_value_body("Device/WiFi/Status")).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert!(reply.body.contains(&0xff));
    assert!(std::str::from_utf8(&reply.body).is_err());
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_drop_stops_the_listener() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let address = address_of(&modem.url())?.to_owned();

    // Act
    drop(modem);
    tokio::task::yield_now().await;

    // Assert
    let kind = TcpStream::connect(address)
        .await
        .err()
        .map(|error| error.kind());
    assert_eq!(kind, Some(std::io::ErrorKind::ConnectionRefused));
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_malformed_req_returns_bad_request()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();

    // Act
    let reply = post(&url, "garbage&req=not-json").await?;
    let recorded = modem.recording().await;

    // Assert
    assert_eq!(reply.status, 400);
    assert_eq!(recorded.len(), 0);
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_refused_is_idempotent() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut modem = FakeModem::start().await?;
    let address = address_of(&modem.url())?.to_owned();
    modem.set_mode(Mode::Refused);
    modem.set_mode(Mode::Refused);
    tokio::task::yield_now().await;

    // Act
    let kind = TcpStream::connect(address)
        .await
        .err()
        .map(|error| error.kind());

    // Assert
    assert_eq!(kind, Some(std::io::ErrorKind::ConnectionRefused));
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_lowercase_percent_escape_decodes() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();

    // Act
    let reply = post(&url, &get_value_body("Device%2fStatus")).await?;
    let recorded = modem.recording().await;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        recorded
            .first()
            .and_then(|request| request.xpath.as_deref()),
        Some("Device/Status")
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_invalid_percent_escape_is_preserved()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();

    // Act
    let reply = post(&url, &get_value_body("Device%ZZStatus")).await?;
    let recorded = modem.recording().await;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        recorded
            .first()
            .and_then(|request| request.xpath.as_deref()),
        Some("Device%ZZStatus")
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_login_auth_error_returns_the_fixture()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut modem = FakeModem::start().await?;
    modem.set_login_reply(Fixture::LoginAuthError);
    let url = modem.url();

    // Act
    let reply = post(&url, &login_body()).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.body.as_slice(),
        Fixture::LoginAuthError.body().as_bytes()
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_get_value_two_xpaths_return_their_own_fixtures()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange: two mapped xpaths share one server lifetime.
    let mut modem = FakeModem::start().await?;
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::XpathValueObject);
    modem.set_get_reply_for("Device/DeviceInfo/Uptime", Fixture::XpathValueTimestamp);
    let url = modem.url();

    // Act
    let object = post(&url, &get_value_body("Device/DeviceInfo")).await?;
    let timestamp = post(&url, &get_value_body("Device/DeviceInfo/Uptime")).await?;

    // Assert
    assert_eq!(object.status, 200);
    assert_eq!(timestamp.status, 200);
    assert_eq!(
        object.body.as_slice(),
        Fixture::XpathValueObject.body().as_bytes()
    );
    assert_eq!(
        timestamp.body.as_slice(),
        Fixture::XpathValueTimestamp.body().as_bytes()
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_get_value_unmapped_xpath_returns_the_default_fixture()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange: only one xpath is mapped.
    let mut modem = FakeModem::start().await?;
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::XpathValueObject);
    let url = modem.url();

    // Act
    let reply = post(&url, &get_value_body("Device/WiFi/Status")).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body.as_slice(), Fixture::XpathValue.body().as_bytes());
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_get_value_mapped_xpath_overrides_the_default_fixture()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange: the mapped xpath must win over the configured default.
    let mut modem = FakeModem::start().await?;
    modem.set_get_reply(Fixture::XpathValueTimestamp);
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::XpathValueObject);
    let url = modem.url();

    // Act
    let reply = post(&url, &get_value_body("Device/DeviceInfo")).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.body.as_slice(),
        Fixture::XpathValueObject.body().as_bytes()
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_get_value_default_setter_serves_unmapped_xpaths()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange: the default setter still overrides every unmapped xpath.
    let mut modem = FakeModem::start().await?;
    modem.set_get_reply(Fixture::XpathValueObject);
    let url = modem.url();

    // Act
    let reply = post(&url, &get_value_body("Device/WiFi/Status")).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.body.as_slice(),
        Fixture::XpathValueObject.body().as_bytes()
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_get_value_without_xpath_returns_the_default_fixture()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange: an xpath-less `getValue` action cannot match a mapping.
    let mut modem = FakeModem::start().await?;
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::XpathValueObject);
    let url = modem.url();

    // Act
    let reply = post(&url, &get_value_body_without_xpath()).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body.as_slice(), Fixture::XpathValue.body().as_bytes());
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_login_ignores_the_get_value_reply_map()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange: a configured read payload must not change the login reply.
    let mut modem = FakeModem::start().await?;
    modem.set_get_reply(Fixture::XpathValueTimestamp);
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::XpathValueObject);
    let url = modem.url();

    // Act
    let reply = post(&url, &login_body()).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.body.as_slice(),
        Fixture::LoginSuccess.body().as_bytes()
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_logout_ignores_the_get_value_reply_map()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange: a configured read payload must not change the logout reply.
    let mut modem = FakeModem::start().await?;
    modem.set_get_reply(Fixture::XpathValueTimestamp);
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::XpathValueObject);
    let url = modem.url();

    // Act
    let reply = post(&url, &logout_body()).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body.as_slice(), Fixture::LoggedOut.body().as_bytes());
    Ok(())
}

/// Return the value that action `index` of one reply carries.
fn reply_value(reply: &Reply, index: usize) -> Option<Value> {
    let body: Value = serde_json::from_slice(&reply.body).ok()?;
    body.pointer(&format!(
        "/reply/actions/{index}/callbacks/0/parameters/value"
    ))
    .cloned()
}

/// Count the write actions in a recording, scanning every action of a batch.
fn count_writes(recorded: &[support::RecordedRequest]) -> usize {
    recorded
        .iter()
        .flat_map(|request| &request.methods)
        .filter(|method| {
            matches!(
                method.as_str(),
                "setValue" | "addChild" | "deleteChild" | "reinitialize"
            )
        })
        .count()
}

#[tokio::test]
async fn test_fake_modem_multi_action_get_value_uses_each_mapped_xpath()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange: two mapped xpaths keep their own fixture; one is unmapped.
    let mut modem = FakeModem::start().await?;
    modem.set_get_reply(Fixture::XpathValue);
    modem.set_get_reply_for("Device/DeviceInfo", Fixture::XpathValueObject);
    modem.set_get_reply_for("Device/DeviceInfo/UpTime", Fixture::XpathValueTimestamp);
    let url = modem.url();
    let body = get_value_batch_body(&[
        "Device/DeviceInfo",
        "Device/DeviceInfo/UpTime",
        "Device/Unmapped",
    ]);

    // Act
    let reply = post(&url, &body).await?;

    // Assert — one action per sent action, each with its own value.
    assert_eq!(reply.status, 200);
    let reply_body: Value = serde_json::from_slice(&reply.body)?;
    let actions = reply_body
        .pointer("/reply/actions")
        .and_then(Value::as_array)
        .ok_or("the reply has an action array")?;
    assert_eq!(actions.len(), 3);
    assert_eq!(
        reply_value(&reply, 0),
        Some(json!({"serial": "A1B2", "up": true}))
    );
    assert_eq!(
        reply_value(&reply, 1),
        Some(json!({"serial": "A1B2", "lastChange": "2026-12-07T16:04:58Z"}))
    );
    assert_eq!(reply_value(&reply, 2), Some(json!("UP")));
    Ok(())
}

#[tokio::test]
async fn test_recorded_request_detects_a_write_in_the_second_action()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange: the harness must expose a write that is not the first action.
    let modem = FakeModem::start().await?;
    let url = modem.url();

    // Act
    let reply = post(&url, &get_value_then_set_value_body()).await?;
    let recorded = modem.recording().await;

    // Assert — the batch is recorded in full and the write is visible.
    assert_eq!(reply.status, 200);
    let request = recorded.first().ok_or("one recorded request")?;
    assert_eq!(request.methods, ["getValue", "setValue"]);
    assert_eq!(request.action_count, 2);
    assert_eq!(count_writes(&recorded), 1);
    Ok(())
}

/// Parse one reply body as JSON.
fn reply_json(reply: &Reply) -> Result<Value, Box<dyn std::error::Error>> {
    Ok(serde_json::from_slice(&reply.body)?)
}

#[tokio::test]
async fn test_fake_modem_set_value_returns_one_ack_action() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();
    let body = write_envelope(&json!([{
        "id": 0,
        "method": "setValue",
        "xpath": "Device/Firewall/Config",
        "parameters": {"value": "HIGH"}
    }]));

    // Act
    let reply = post(&url, &body).await?;
    let reply_body = reply_json(&reply)?;

    // Assert — one successful action for the one sent action.
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply_body
            .pointer("/reply/error/description")
            .and_then(Value::as_str),
        Some("XMO_REQUEST_NO_ERR")
    );
    assert_eq!(
        reply_body
            .pointer("/reply/actions")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    assert_eq!(
        reply_body
            .pointer("/reply/actions/0/error/code")
            .and_then(Value::as_i64),
        Some(16_777_238)
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_write_batch_returns_one_action_per_sent_action()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();
    let body = write_envelope(&json!([
        {
            "id": 0,
            "method": "setValue",
            "xpath": "Device/A",
            "parameters": {"value": "a"}
        },
        {
            "id": 1,
            "method": "addChild",
            "xpath": "Device/B",
            "parameters": {"value": {}}
        }
    ]));

    // Act
    let reply = post(&url, &body).await?;
    let reply_body = reply_json(&reply)?;

    // Assert — the reply keeps the sent order and count.
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply_body
            .pointer("/reply/actions")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(
        reply_body
            .pointer("/reply/actions/1/id")
            .and_then(Value::as_u64),
        Some(1)
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_write_override_returns_the_failure_action()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut modem = FakeModem::start().await?;
    modem.set_write_reply_for(
        "deleteChild",
        "Device/NoSuchChild",
        Fixture::XpathUnknownPathError,
    );
    let url = modem.url();

    // Act
    let reply = post(&url, &one_write_body("deleteChild", "Device/NoSuchChild")).await?;
    let reply_body = reply_json(&reply)?;

    // Assert — the override marks the request and the action as failed.
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply_body
            .pointer("/reply/error/description")
            .and_then(Value::as_str),
        Some("XMO_REQUEST_ACTION_ERR")
    );
    assert_eq!(
        reply_body
            .pointer("/reply/actions/0/error/description")
            .and_then(Value::as_str),
        Some("XMO_UNKNOWN_PATH_ERR")
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_write_override_matches_only_its_method_and_xpath()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let mut modem = FakeModem::start().await?;
    modem.set_write_reply_for(
        "deleteChild",
        "Device/NoSuchChild",
        Fixture::XpathUnknownPathError,
    );
    let url = modem.url();

    // Act
    let mapped = post(&url, &one_write_body("deleteChild", "Device/NoSuchChild")).await?;
    let other = post(&url, &one_write_body("deleteChild", "Device/OtherChild")).await?;

    // Assert
    assert_eq!(
        reply_json(&mapped)?
            .pointer("/reply/actions/0/error/code")
            .and_then(Value::as_i64),
        Some(16_777_221)
    );
    assert_eq!(
        reply_json(&other)?
            .pointer("/reply/actions/0/error/code")
            .and_then(Value::as_i64),
        Some(16_777_238)
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_reboot_returns_an_ack() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();

    // Act
    let reply = post(&url, &one_write_body("reboot", "Device")).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply_json(&reply)?
            .pointer("/reply/actions/0/error/code")
            .and_then(Value::as_i64),
        Some(16_777_238)
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_reinitialize_returns_an_ack() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();

    // Act
    let reply = post(&url, &one_write_body("reinitialize", "Device")).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply_json(&reply)?
            .pointer("/reply/actions/0/error/code")
            .and_then(Value::as_i64),
        Some(16_777_238)
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_change_clear_password_returns_an_ack()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();

    // Act
    let reply = post(
        &url,
        &one_write_body("changeClearPassword", "Device/UserAccounts"),
    )
    .await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply_json(&reply)?
            .pointer("/reply/actions/0/error/code")
            .and_then(Value::as_i64),
        Some(16_777_238)
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_nslookup_returns_an_ack() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();

    // Act
    let reply = post(&url, &one_write_body("nslookup", "Device")).await?;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply_json(&reply)?
            .pointer("/reply/actions/0/error/code")
            .and_then(Value::as_i64),
        Some(16_777_238)
    );
    Ok(())
}

#[tokio::test]
async fn test_fake_modem_records_the_write_parameters() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let modem = FakeModem::start().await?;
    let url = modem.url();
    let body = write_envelope(&json!([{
        "id": 0,
        "method": "setValue",
        "xpath": "Device/Firewall/Config",
        "parameters": {"value": "HIGH"}
    }]));

    // Act
    let reply = post(&url, &body).await?;
    let recorded = modem.recording().await;

    // Assert
    assert_eq!(reply.status, 200);
    assert_eq!(
        recorded.first().and_then(|request| request
            .request
            .pointer("/request/actions/0/parameters/value")),
        Some(&json!("HIGH"))
    );
    Ok(())
}

// SPDX-License-Identifier: MIT

//! Prove the auth/session re-login layer against a loopback fake modem.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::Duration;

use sagemcom_api::{
    ApiMode, Client, ClientConfig, EncryptionMethod, RandNonceSource, ReqwestTransport,
    auth_key_sha512, credential_sha512, sha512_hex,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const USER: &str = "admin";
const CREDENTIAL: &str = "fixture-input"; // ggignore — non-secret test fixture
const SESSION_ID: i64 = 12_345;
const LOGIN_NONCE: &str = "abcdef1234567890";

fn invalid_session_reply() -> Vec<u8> {
    json!({
        "reply": {
            "error": {
                "description": "XMO_INVALID_SESSION_ERR",
                "info": "Invalid session"
            },
            "uid": 1
        }
    })
    .to_string()
    .into_bytes()
}

fn login_reply() -> Vec<u8> {
    json!({
        "reply": {
            "error": {"description": "XMO_REQUEST_NO_ERR"},
            "actions": [{
                "error": {"description": "XMO_NO_ERR"},
                "callbacks": [{
                    "parameters": {"id": SESSION_ID, "nonce": LOGIN_NONCE}
                }]
            }]
        }
    })
    .to_string()
    .into_bytes()
}

fn value_reply(value: &str) -> Vec<u8> {
    json!({
        "reply": {
            "error": {"description": "XMO_REQUEST_NO_ERR"},
            "actions": [{
                "error": {"description": "XMO_NO_ERR"},
                "callbacks": [{"parameters": {"value": value}}]
            }]
        }
    })
    .to_string()
    .into_bytes()
}

async fn start_server(
    responses: Vec<Vec<u8>>,
) -> std::io::Result<(
    SocketAddr,
    tokio::task::JoinHandle<std::io::Result<Vec<Value>>>,
)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    let server = tokio::spawn(serve(listener, responses));
    Ok((address, server))
}

fn config(address: SocketAddr) -> ClientConfig {
    ClientConfig {
        host: format!("http://{address}"),
        user: USER.to_owned(),
        password: CREDENTIAL.to_owned(),
        saltrouter_compat: false,
        authentication_method: EncryptionMethod::Sha512,
        api_mode: ApiMode::Legacy,
        min_request_interval: Duration::ZERO,
    }
}

/// Serve one scripted response per request, in order.
async fn serve(listener: TcpListener, responses: Vec<Vec<u8>>) -> std::io::Result<Vec<Value>> {
    let mut queued: VecDeque<Vec<u8>> = responses.into();
    let mut recorded = Vec::new();
    loop {
        let (mut stream, _peer) = listener.accept().await?;
        loop {
            let Some(body) = read_request(&mut stream).await? else {
                break;
            };
            recorded.push(parse_req(&body)?);
            let Some(response) = queued.pop_front() else {
                return Ok(recorded);
            };
            write_response(&mut stream, &response).await?;
            if queued.is_empty() {
                return Ok(recorded);
            }
        }
        if queued.is_empty() {
            return Ok(recorded);
        }
    }
}

async fn read_request(stream: &mut TcpStream) -> std::io::Result<Option<Vec<u8>>> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let Some(end) = header_end(&buffer) else {
            if !read_more(stream, &mut buffer, &mut chunk).await? {
                return Ok(None);
            }
            continue;
        };
        let headers = buffer.get(..end).unwrap_or_default();
        let body_start = end + 4;
        let total = body_start.saturating_add(content_length(headers));
        while buffer.len() < total {
            if !read_more(stream, &mut buffer, &mut chunk).await? {
                break;
            }
        }
        let body_end = total.min(buffer.len());
        let body = buffer.get(body_start..body_end).unwrap_or_default();
        return Ok(Some(body.to_vec()));
    }
}

/// Append one read to the buffer; return false at end of stream.
async fn read_more(
    stream: &mut TcpStream,
    buffer: &mut Vec<u8>,
    chunk: &mut [u8],
) -> std::io::Result<bool> {
    let read = stream.read(chunk).await?;
    if read == 0 {
        return Ok(false);
    }
    buffer.extend_from_slice(chunk.get(..read).unwrap_or_default());
    Ok(true)
}

fn header_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

fn content_length(headers: &[u8]) -> usize {
    String::from_utf8_lossy(headers)
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
}

async fn write_response(stream: &mut TcpStream, body: &[u8]) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: keep-alive\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

fn parse_req(body: &[u8]) -> std::io::Result<Value> {
    let field = body.strip_prefix(b"req=").unwrap_or(body);
    let decoded = percent_decode(field);
    serde_json::from_slice(&decoded)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

fn percent_decode(value: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(value.len());
    let mut index = 0;
    while let Some(&byte) = value.get(index) {
        match byte {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = value.get(index + 1).and_then(|byte| hex_value(*byte));
                let low = value.get(index + 2).and_then(|byte| hex_value(*byte));
                if let (Some(high), Some(low)) = (high, low) {
                    decoded.push((high << 4) | low);
                    index += 3;
                } else {
                    decoded.push(byte);
                    index += 1;
                }
            }
            _ => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    decoded
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn request_body(requests: &[Value], index: usize) -> Result<&Value, &'static str> {
    requests
        .get(index)
        .and_then(|request| request.get("request"))
        .ok_or("request body is missing")
}

fn action_method(requests: &[Value], index: usize) -> Result<&str, &'static str> {
    request_body(requests, index)?
        .pointer("/actions/0/method")
        .and_then(Value::as_str)
        .ok_or("action method is missing")
}

#[tokio::test]
async fn session_relogin() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange — an invalid session, then a successful login, then the retried read.
    let (address, server) = start_server(vec![
        invalid_session_reply(),
        login_reply(),
        value_reply("UP"),
    ])
    .await?;
    let mut client = Client::new(ReqwestTransport::new()?, config(address), RandNonceSource);

    // Act
    let value = client
        .get_value_by_xpath("Device/WiFi/Radios/Radio[@uid='1']/Status")
        .await?;

    // Assert
    assert_eq!(value, json!("UP"));
    let requests = server.await??;
    assert_eq!(requests.len(), 3);
    assert_eq!(action_method(&requests, 0)?, "getValue");
    assert_eq!(action_method(&requests, 1)?, "logIn");
    assert_eq!(action_method(&requests, 2)?, "getValue");

    let login = request_body(&requests, 1)?;
    assert_eq!(login.get("session-id").and_then(Value::as_i64), Some(0));
    assert_eq!(login.get("id").and_then(Value::as_i64), Some(0));

    let retried = request_body(&requests, 2)?;
    assert_eq!(
        retried.get("session-id").and_then(Value::as_i64),
        Some(SESSION_ID)
    );
    Ok(())
}

#[tokio::test]
async fn invalid_session_relogin() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let (address, server) = start_server(vec![
        invalid_session_reply(),
        login_reply(),
        value_reply("UP"),
    ])
    .await?;
    let mut client = Client::new(ReqwestTransport::new()?, config(address), RandNonceSource);

    // Act
    let value = client
        .get_value_by_xpath("Device/DeviceInfo/SerialNumber")
        .await?;

    // Assert
    assert_eq!(value, json!("UP"));
    let requests = server.await??;
    assert_eq!(requests.len(), 3);

    let login = request_body(&requests, 1)?;
    assert_eq!(login.get("session-id").and_then(Value::as_i64), Some(0));
    let cnonce = login
        .get("cnonce")
        .and_then(Value::as_u64)
        .ok_or("login cnonce is missing")?;
    let request_id = login
        .get("id")
        .and_then(Value::as_i64)
        .ok_or("login id is missing")?;

    // The invalid-session reset emptied the nonce, so the login credential is
    // derived from "" rather than from the previous session nonce.
    let password_hash = sha512_hex(CREDENTIAL);
    let credential = credential_sha512(USER, "", &password_hash);
    let expected = auth_key_sha512(&credential, request_id, cnonce);
    assert_eq!(
        login.get("auth-key").and_then(Value::as_str),
        Some(expected.as_str())
    );
    Ok(())
}

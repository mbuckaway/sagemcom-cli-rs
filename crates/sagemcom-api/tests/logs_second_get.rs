// SPDX-License-Identifier: MIT

//! Prove the second log GET against a loopback HTTP responder.
//!
//! The responder is a hand-written `tokio::net::TcpListener` that captures the
//! request line and headers, because the test must prove the second request is
//! a bare `GET` with no form field and no auth/envelope header.

use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use sagemcom_api::{
    ApiMode, Client, ClientConfig, EncryptionMethod, RandNonceSource, ReqwestTransport,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const USER: &str = "admin";
const CREDENTIAL: &str = "fixture-input"; // ggignore — non-secret test fixture

/// Hold one captured request: the request line fields, headers and raw body.
#[derive(Debug)]
struct RecordedRequest {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// Hold one scripted response.
struct ScriptedResponse {
    status_line: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
}

/// Read the fixture and return its `reply` object wrapped in a response body.
fn fixture_reply() -> io::Result<Vec<u8>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/python-sagemcom-api/logs_shape.json");
    let text = std::fs::read_to_string(path)?;
    let fixture: Value = serde_json::from_str(&text)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let reply = fixture
        .get("reply")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "fixture has no reply object"))?;
    serde_json::to_vec(&json!({"reply": reply}))
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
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

async fn start_server(
    responses: Vec<ScriptedResponse>,
) -> io::Result<(
    SocketAddr,
    tokio::task::JoinHandle<io::Result<Vec<RecordedRequest>>>,
)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    let server = tokio::spawn(serve(listener, responses));
    Ok((address, server))
}

/// Serve one scripted response per request, in order, keeping the connection
/// alive so a client can reuse it.
async fn serve(
    listener: TcpListener,
    responses: Vec<ScriptedResponse>,
) -> io::Result<Vec<RecordedRequest>> {
    let mut queued: VecDeque<ScriptedResponse> = responses.into();
    let mut recorded = Vec::new();
    loop {
        let (mut stream, _peer) = listener.accept().await?;
        loop {
            let Some(request) = read_request(&mut stream).await? else {
                break;
            };
            recorded.push(request);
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

async fn read_request(stream: &mut TcpStream) -> io::Result<Option<RecordedRequest>> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let Some(end) = header_end(&buffer) else {
            if !read_more(stream, &mut buffer, &mut chunk).await? {
                return Ok(None);
            }
            continue;
        };
        let head = buffer.get(..end).unwrap_or_default();
        let mut request = parse_head(head)?;
        let body_start = end + 4;
        let total = body_start.saturating_add(content_length(head));
        while buffer.len() < total {
            if !read_more(stream, &mut buffer, &mut chunk).await? {
                break;
            }
        }
        let body_end = total.min(buffer.len());
        request.body = buffer
            .get(body_start..body_end)
            .unwrap_or_default()
            .to_vec();
        return Ok(Some(request));
    }
}

/// Append one read to the buffer; return false at end of stream.
async fn read_more(
    stream: &mut TcpStream,
    buffer: &mut Vec<u8>,
    chunk: &mut [u8],
) -> io::Result<bool> {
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

fn parse_head(head: &[u8]) -> io::Result<RecordedRequest> {
    let text = String::from_utf8_lossy(head);
    let mut lines = text.lines();
    let request_line = lines
        .next()
        .ok_or_else(|| invalid_request("missing request line"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| invalid_request("missing method"))?
        .to_owned();
    let target = parts
        .next()
        .ok_or_else(|| invalid_request("missing target"))?
        .to_owned();
    let headers = lines
        .filter_map(|line| {
            line.split_once(':')
                .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        })
        .collect();
    Ok(RecordedRequest {
        method,
        target,
        headers,
        body: Vec::new(),
    })
}

fn invalid_request(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

async fn write_response(stream: &mut TcpStream, response: &ScriptedResponse) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
         Connection: keep-alive\r\n\r\n",
        response.status_line,
        response.content_type,
        response.body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(&response.body).await?;
    stream.flush().await
}

#[tokio::test]
async fn api_logs_second_get() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange — the fixture reply answers the action, then the log body.
    let (address, server) = start_server(vec![
        ScriptedResponse {
            status_line: "200 OK",
            content_type: "application/json",
            body: fixture_reply()?,
        },
        ScriptedResponse {
            status_line: "200 OK",
            content_type: "text/plain",
            body: b"<redacted-log-line>".to_vec(),
        },
    ])
    .await?;
    let mut client = Client::new(ReqwestTransport::new()?, config(address), RandNonceSource);

    // Act
    let text = client.get_logs().await?;

    // Assert — the first request is the legacy action; the second is a bare GET
    // of the returned URI with no form field and no auth/envelope header.
    assert_eq!(text, "<redacted-log-line>");
    let requests = server.await??;
    assert_eq!(requests.len(), 2);

    let first = requests.first().ok_or("first request is missing")?;
    assert_eq!(
        format!("{} {}", first.method, first.target),
        "POST /cgi/json-req"
    );

    let second = requests.get(1).ok_or("second request is missing")?;
    assert_eq!(
        format!("{} {}", second.method, second.target),
        "GET /logs/vendor.log"
    );
    assert_eq!(second.body, Vec::<u8>::new());
    assert!(second.headers.iter().all(|(name, _)| !matches!(
        name.as_str(),
        "cookie" | "auth-key" | "session-id" | "authorization"
    )));
    assert!(
        second
            .headers
            .iter()
            .all(|(name, _)| name != "content-type")
    );
    Ok(())
}

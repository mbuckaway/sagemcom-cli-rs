// SPDX-License-Identifier: MIT

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::time::Duration;

use reqwest::Method;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::{
    HttpRequest, HttpResponse, ReqwestTransport, Transport, TransportError, classify_error,
};
use crate::errors::ApiError;

fn http_response_with_headers(status_line: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status_line}\r\ncontent-length: {}\r\nconnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        let _ = write!(response, "{name}: {value}\r\n");
    }
    response.push_str("\r\n");
    let mut response = response.into_bytes();
    response.extend_from_slice(body);
    response
}

const JSON_REQ: &str = r#"{"a":"b c"}"#;
const JSON_REQ_ENCODED: &str = "%7B%22a%22%3A%22b+c%22%7D";
const NON_UTF8_BODY: [u8; 9] = [0x7b, 0x22, 0x61, 0x22, 0x3a, 0x22, 0xff, 0x22, 0x7d];

struct TestServer {
    address: SocketAddr,
    handle: tokio::task::JoinHandle<Result<Vec<u8>, std::io::Error>>,
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn content_length(headers: &str) -> usize {
    headers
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

async fn read_request(stream: &mut TcpStream) -> Result<Vec<u8>, std::io::Error> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
        let Some(head_end) = find_subslice(&buffer, b"\r\n\r\n") else {
            continue;
        };
        let headers = String::from_utf8_lossy(&buffer[..head_end]);
        let body_start = head_end + 4;
        if buffer.len() >= body_start + content_length(&headers) {
            break;
        }
    }
    Ok(buffer)
}

fn http_response(status_line: &str, body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status_line}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}

async fn start_server(response: Vec<u8>) -> Result<TestServer, std::io::Error> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let (mut stream, _peer) = listener.accept().await?;
        let request = read_request(&mut stream).await?;
        stream.write_all(&response).await?;
        stream.shutdown().await?;
        Ok(request)
    });
    Ok(TestServer { address, handle })
}

async fn start_stalling_server() -> Result<(SocketAddr, tokio::task::JoinHandle<()>), std::io::Error>
{
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        if let Ok((stream, _peer)) = listener.accept().await {
            let _guard = stream;
            std::future::pending::<()>().await;
        }
    });
    Ok((address, handle))
}

fn url_for(address: SocketAddr, path: &str) -> String {
    format!("http://{address}{path}")
}

fn request_line(request: &[u8]) -> Option<&str> {
    let head_end = find_subslice(request, b"\r\n\r\n")?;
    let head = std::str::from_utf8(&request[..head_end]).ok()?;
    head.split("\r\n").next()
}

fn header_value<'a>(request: &'a [u8], name: &str) -> Option<&'a str> {
    let head_end = find_subslice(request, b"\r\n\r\n")?;
    let head = std::str::from_utf8(&request[..head_end]).ok()?;
    head.split("\r\n").skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key.eq_ignore_ascii_case(name) {
            Some(value.trim())
        } else {
            None
        }
    })
}

fn request_body(request: &[u8]) -> &[u8] {
    match find_subslice(request, b"\r\n\r\n") {
        Some(head_end) => &request[head_end + 4..],
        None => &[],
    }
}

fn post_json(url: String) -> HttpRequest {
    HttpRequest {
        method: Method::POST,
        url,
        headers: Vec::new(),
        form: vec![("req".to_owned(), JSON_REQ.to_owned())],
    }
}

#[tokio::test]
async fn test_transport_sends_form_post() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let server = start_server(http_response("200 OK", b"ok")).await?;
    let transport = ReqwestTransport::new()?;
    let request = post_json(url_for(server.address, "/cgi/json-req"));

    // Act
    let response = transport.execute(request).await?;
    let received = server.handle.await??;

    // Assert
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"ok".to_vec());
    assert_eq!(request_line(&received), Some("POST /cgi/json-req HTTP/1.1"));
    assert_eq!(
        header_value(&received, "content-type"),
        Some("application/x-www-form-urlencoded")
    );
    assert_eq!(
        request_body(&received),
        format!("req={JSON_REQ_ENCODED}").as_bytes()
    );
    Ok(())
}

#[tokio::test]
async fn http_request_headers_are_sent() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let server = start_server(http_response("200 OK", b"ok")).await?;
    let transport = ReqwestTransport::new()?;
    let mut request = post_json(url_for(server.address, "/cgi/json-req"));
    request.headers = vec![
        ("x-session".to_owned(), "abc123".to_owned()),
        ("cookie".to_owned(), "sess=secret".to_owned()),
    ];

    // Act
    let response = transport.execute(request).await?;
    let received = server.handle.await??;

    // Assert
    assert_eq!(response.status, 200);
    assert_eq!(header_value(&received, "x-session"), Some("abc123"));
    assert_eq!(header_value(&received, "cookie"), Some("sess=secret"));
    Ok(())
}

#[tokio::test]
async fn http_response_headers_are_collected()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let server = start_server(http_response_with_headers(
        "200 OK",
        &[("X-Session", "abc"), ("Set-Cookie", "sess=1; Path=/")],
        b"ok",
    ))
    .await?;
    let transport = ReqwestTransport::new()?;
    let request = post_json(url_for(server.address, "/cgi/json-req"));

    // Act
    let response = transport.execute(request).await?;
    server.handle.await??;

    // Assert — names are lower-cased and every value survives.
    assert_eq!(
        response.headers,
        vec![
            ("content-length".to_owned(), "2".to_owned()),
            ("connection".to_owned(), "close".to_owned()),
            ("x-session".to_owned(), "abc".to_owned()),
            ("set-cookie".to_owned(), "sess=1; Path=/".to_owned()),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn test_transport_preserves_non_utf8_body()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let server = start_server(http_response("200 OK", &NON_UTF8_BODY)).await?;
    let transport = ReqwestTransport::new()?;
    let request = post_json(url_for(server.address, "/cgi/json-req"));

    // Act
    let response = transport.execute(request).await?;
    server.handle.await??;

    // Assert
    assert_eq!(response.body, NON_UTF8_BODY);
    Ok(())
}

#[tokio::test]
async fn test_transport_maps_refused_connection()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    drop(listener);
    let transport = ReqwestTransport::new()?;
    let request = HttpRequest {
        method: Method::POST,
        url: url_for(address, "/cgi/json-req"),
        headers: Vec::new(),
        form: Vec::new(),
    };

    // Act
    let result = transport.execute(request).await;

    // Assert
    assert!(matches!(result, Err(TransportError::Connect(_))));
    Ok(())
}

#[test]
fn http_request_debug_redacts_form() {
    // Arrange — the form field carries the serialized envelope, which holds
    // the session id and the auth key.
    let request = HttpRequest {
        method: Method::POST,
        url: "http://192.168.1.1/cgi/json-req".to_owned(),
        headers: Vec::new(),
        form: vec![(
            "req".to_owned(),
            r#"{"request":{"session-id":12345,"auth-key":"deadbeef"}}"#.to_owned(),
        )],
    };

    // Act
    let rendered = format!("{request:?}");

    // Assert
    assert!(!rendered.contains("session-id"));
    assert!(!rendered.contains("12345"));
    assert!(!rendered.contains("auth-key"));
    assert!(!rendered.contains("deadbeef"));
    assert!(rendered.contains("POST"));
    assert!(rendered.contains("http://192.168.1.1/cgi/json-req"));
}

#[test]
fn http_request_debug_redacts_cookie() {
    // Arrange — the cookie header carries the REST session credential.
    let request = HttpRequest {
        method: Method::GET,
        url: "http://192.168.1.1/api/v1/device".to_owned(),
        headers: vec![
            ("cookie".to_owned(), "sess=secret-cookie-value".to_owned()),
            ("x-trace".to_owned(), "trace-id".to_owned()),
        ],
        form: Vec::new(),
    };

    // Act
    let rendered = format!("{request:?}");

    // Assert
    assert!(!rendered.contains("secret-cookie-value"));
    assert!(rendered.contains("cookie"));
    assert!(rendered.contains("x-trace"));
    assert!(rendered.contains("***"));
    assert!(rendered.contains("GET"));
    assert!(rendered.contains("http://192.168.1.1/api/v1/device"));
}

#[test]
fn http_response_debug_redacts_set_cookie() {
    // Arrange — the set-cookie header carries a session credential.
    let response = HttpResponse {
        status: 200,
        headers: vec![
            (
                "set-cookie".to_owned(),
                "sess=secret-cookie-value".to_owned(),
            ),
            ("content-type".to_owned(), "application/json".to_owned()),
        ],
        body: b"{}".to_vec(),
    };

    // Act
    let rendered = format!("{response:?}");

    // Assert
    assert!(!rendered.contains("secret-cookie-value"));
    assert!(rendered.contains("set-cookie"));
    assert!(rendered.contains("content-type"));
    assert!(rendered.contains("***"));
    assert!(rendered.contains("200"));
}

#[test]
fn classify_error_table() {
    // Arrange: timeout wins over connect, because the timing cause is the
    // one the caller can act on.

    // Act and Assert
    assert_eq!(
        classify_error(true, true, "timed out while connecting"),
        TransportError::Timeout
    );
    assert_eq!(
        classify_error(true, false, "timed out"),
        TransportError::Timeout
    );
    assert_eq!(
        classify_error(false, true, "connection refused"),
        TransportError::Connect("connection refused".to_owned())
    );
    assert_eq!(
        classify_error(false, false, "connection reset by peer"),
        TransportError::Io("connection reset by peer".to_owned())
    );
}

#[tokio::test]
async fn test_transport_sets_user_agent() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let server = start_server(http_response("200 OK", b"ok")).await?;
    let transport = ReqwestTransport::new()?;
    let request = post_json(url_for(server.address, "/cgi/json-req"));

    // Act
    let response = transport.execute(request).await?;
    let received = server.handle.await??;

    // Assert
    assert_eq!(response.status, 200);
    assert_eq!(
        header_value(&received, "user-agent"),
        Some("Python_Sagemcom")
    );
    Ok(())
}

#[tokio::test]
async fn test_transport_returns_non_success_status()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let server = start_server(http_response("401 Unauthorized", b"{}")).await?;
    let transport = ReqwestTransport::new()?;
    let request = post_json(url_for(server.address, "/cgi/json-req"));

    // Act
    let response = transport.execute(request).await?;
    server.handle.await??;

    // Assert
    assert_eq!(response.status, 401);
    Ok(())
}

#[tokio::test]
async fn test_transport_maps_timeout() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let (address, server) = start_stalling_server().await?;
    let transport = ReqwestTransport::new()?.with_timeout_for_test(Duration::from_millis(50));
    let request = HttpRequest {
        method: Method::POST,
        url: url_for(address, "/cgi/json-req"),
        headers: Vec::new(),
        form: Vec::new(),
    };

    // Act
    let result = transport.execute(request).await;

    // Assert
    assert!(matches!(result, Err(TransportError::Timeout)));
    server.abort();
    Ok(())
}

#[test]
fn test_reqwest_transport_new_sets_fifteen_second_timeout() -> Result<(), TransportError> {
    // Arrange
    let transport = ReqwestTransport::new()?;

    // Act
    let timeout = transport.timeout();

    // Assert
    assert_eq!(timeout, Duration::from_secs(15));
    Ok(())
}

#[test]
fn test_reqwest_transport_with_missing_ca_cert_returns_tls_error() -> Result<(), TransportError> {
    // Arrange
    let transport = ReqwestTransport::new()?;
    let missing = std::env::temp_dir().join(format!("re0-missing-{}-ca.pem", std::process::id()));

    // Act
    let result = transport.with_ca_cert(&missing);

    // Assert
    assert!(matches!(result, Err(TransportError::Tls(_))));
    Ok(())
}

const CERT_ONE: &str = r"-----BEGIN CERTIFICATE-----
MIIC2zCCAcOgAwIBAgIBATANBgkqhkiG9w0BAQsFADAXMRUwEwYDVQQDDAxyZTAt
dGVzdC1vbmUwHhcNMjYxMjA2MjAwMDQyWhcNNDYxMjAxMjAwMDQyWjAXMRUwEwYD
VQQDDAxyZTAtdGVzdC1vbmUwggEiMA0GCSqGSIb3DQEBAQUAA4IBDwAwggEKAoIB
AQC3KCiiChzn3I0XbKqgpYmNrlc6D2gYL/Qb4092gIbUOq+i92SFSiteu/BY7GE4
H5vnIK2ivpVRK/oxSeyNb5spILnzlRPUzgXGwflN+pMvHWOFtgs+pbqArcC7l3bV
r9IzluAK3YKVXPjE+CAZLzSckcRgs/3YMi+CXCVKLvWIZQfEP/BGShvocGe3BV/D
vz4HsVs8+iITSvaVM2VLwlMCxt8BZey3jyPD/f67GywaS2taS1TvlL7hfOqfe+Eh
U2lpZ/wfuZOZNQmyNYHjfph6W7HWgM+41H73+yNRjZR4orLcW2LSGyi4etY2rQGg
D4dfo6+CIOEQRzJPpdZ4HgfxAgMBAAGjMjAwMB0GA1UdDgQWBBQpbwY69qXZmHTr
afyOmlwCEaO+0zAPBgNVHRMBAf8EBTADAQH/MA0GCSqGSIb3DQEBCwUAA4IBAQBf
oqaGKn5VEyqcWPPGi64+tPnBnIw9c09a+XVI1DFmjN4dIsoSrKzP+7WPeb2imGPO
TOLPImKKMb/V5KueEx7KS7k3SGm5Giu4YUjR/UOYknEsHX+gF1likWXn6dZb5GQz
HBNSbq+FQuO2QFaDD+soST/ypGu58c4WrLq/rYQnImB47kbMj0w7xiNgkrEtBfei
Az4YuWbBLaceG7whXhNFF1DosR17B1ZMf7uVLAKHEYG8w1UxBBZiMkUKkLM3rClL
q+TkEr+UdAlWTKnasfXq65vsAbhRRW6QOf6uruYp1l1cgUtFeVRRvjYRCkU0SV8h
vbsPZG9L5Ymgmpy57OQZ
-----END CERTIFICATE-----
";

const CERT_TWO: &str = r"-----BEGIN CERTIFICATE-----
MIIC2zCCAcOgAwIBAgIBAjANBgkqhkiG9w0BAQsFADAXMRUwEwYDVQQDDAxyZTAt
dGVzdC10d28wHhcNMjYxMjA2MjAwMDQyWhcNNDYxMjAxMjAwMDQyWjAXMRUwEwYD
VQQDDAxyZTAtdGVzdC10d28wggEiMA0GCSqGSIb3DQEBAQUAA4IBDwAwggEKAoIB
AQDcaHREU4GJXMv1ppUOQbPkv6YTS1nn6iC7AKuSr/ZZms6P12Sqx/n6JMTO86VY
ATmHzjkCua5TQOV7WJuL6DuUeNJE+tJOfbTzztVAmJOuQoiJYHG2ew8upsRXeZoi
s0vfhNHaxq2vM1N6Z21Yl6e3YRdtVreDBRLQHCPtrZjooOZ19uX214HVPfODTkpL
trolOJqKtrNacU2HCsTGRYgF9cv+GfxYzacL5PzTShfCf5KqvQw+DUwvUbtNi3pC
ChtB7D31Xph3Q8MX8oXHe0Rpxv0dLuePrOXEuC8hSQZLZX8QW3q6tJKB0lnc6a7w
XgdDNnFrTNEX1chgyJhmBwufAgMBAAGjMjAwMB0GA1UdDgQWBBRTAJ48d62T2vui
1hCwqKgGEobN2zAPBgNVHRMBAf8EBTADAQH/MA0GCSqGSIb3DQEBCwUAA4IBAQBL
6TGwW8FzDxAzzGSN7nSb2UXagUCpVkrRNasewXviCElv5xo2HT5DGCt/35LyQTMM
13JtghxneBpT9+V/gnj/l08mHnB/vGRM4//3wbcioyHV4R11D/wRUzW2GSIIokLY
Hy9nDnIrwG/nmu7PrlcRoS7Yn0Z7PZOxY+cZdBEDaLbc5FGjR6vsm5xyGpVRGk4e
RZ3XXDMaAz4gRsAFf5+4+ucWht/Zo2rbrS8oYqal8X4UC3gqkhO7wsz1nvYAFKtB
je21JKOe1+1fJaW8VCDgGUkN6pC1wpkiYqVAddezpgoIqiUazc80TIDfBkk39DRA
YgDNoMwlLQrfWJkMq2I2
-----END CERTIFICATE-----
";

fn write_pem(label: &str, contents: &str) -> Result<std::path::PathBuf, std::io::Error> {
    let path = std::env::temp_dir().join(format!("{label}-{}.pem", std::process::id()));
    std::fs::write(&path, contents)?;
    Ok(path)
}

#[tokio::test]
async fn test_transport_with_insecure_reuses_one_client()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let first = start_server(http_response("200 OK", b"one")).await?;
    let second = start_server(http_response("200 OK", b"two")).await?;
    let transport = ReqwestTransport::new()?.with_insecure(true);

    // Act
    let first_response = transport
        .execute(post_json(url_for(first.address, "/cgi/json-req")))
        .await?;
    let second_response = transport
        .execute(post_json(url_for(second.address, "/cgi/json-req")))
        .await?;
    first.handle.await??;
    second.handle.await??;

    // Assert
    assert_eq!(first_response.body, b"one".to_vec());
    assert_eq!(second_response.body, b"two".to_vec());
    assert_eq!(transport.client_build_count(), 2);
    Ok(())
}

#[test]
fn test_reqwest_transport_with_ca_cert_trusts_every_bundle_certificate()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_pem("re0-two-cert", &format!("{CERT_ONE}{CERT_TWO}"))?;
    let transport = ReqwestTransport::new()?;

    // Act
    let transport = transport.with_ca_cert(&path)?;

    // Assert
    std::fs::remove_file(&path)?;
    assert_eq!(transport.trust_anchor_count(), 2);
    Ok(())
}

#[test]
fn test_reqwest_transport_with_ca_cert_without_certificate_returns_tls_error()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_pem("re0-empty-cert", "")?;
    let transport = ReqwestTransport::new()?;

    // Act
    let result = transport.with_ca_cert(&path);

    // Assert
    std::fs::remove_file(&path)?;
    assert_eq!(
        result.err().map(|error| error.to_string()),
        Some("tls error: the PEM file holds no certificate".to_owned())
    );
    Ok(())
}

#[test]
fn test_reqwest_transport_with_malformed_ca_cert_returns_tls_error()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let path = write_pem(
        "re0-broken-cert",
        "-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----\n",
    )?;
    let transport = ReqwestTransport::new()?;

    // Act
    let result = transport.with_ca_cert(&path);

    // Assert
    std::fs::remove_file(&path)?;
    assert!(matches!(result, Err(TransportError::Tls(_))));
    Ok(())
}

#[tokio::test]
async fn test_transport_with_insecure_sends_request()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let server = start_server(http_response("200 OK", b"ok")).await?;
    let transport = ReqwestTransport::new()?.with_insecure(true);
    let request = post_json(url_for(server.address, "/cgi/json-req"));

    // Act
    let response = transport.execute(request).await?;
    server.handle.await??;

    // Assert
    assert_eq!(response.status, 200);
    Ok(())
}

#[test]
fn test_reqwest_transport_new_reports_no_custom_trust_anchor() -> Result<(), TransportError> {
    // Arrange
    let transport = ReqwestTransport::new()?;

    // Act
    let count = transport.trust_anchor_count();

    // Assert
    assert_eq!(count, 0);
    Ok(())
}

#[test]
fn test_reqwest_transport_new_keeps_certificate_verification() -> Result<(), TransportError> {
    // Arrange
    let transport = ReqwestTransport::new()?;

    // Act
    let accepts_invalid = transport.accepts_invalid_certs();

    // Assert
    assert!(!accepts_invalid);
    Ok(())
}

#[test]
fn test_reqwest_transport_with_insecure_reports_verification_disabled() -> Result<(), TransportError>
{
    // Arrange
    let transport = ReqwestTransport::new()?.with_insecure(true);

    // Act
    let accepts_invalid = transport.accepts_invalid_certs();

    // Assert
    assert!(accepts_invalid);
    Ok(())
}

#[test]
fn parse_json_lenient() {
    // Arrange — a trailing comma before `]`, one before `}`, and an escaped
    // quote whose string holds `,}` that the scanner must not touch.
    let text = r#"{"a": [1, 2,], "b": "q\"x,}",}"#;

    // Act
    let result = super::parse_json_lenient(text);

    // Assert
    assert_eq!(result, Ok(json!({"a": [1, 2], "b": "q\"x,}"})));
}

#[test]
fn parse_json_lenient_string_with_comma_untouched() {
    // Arrange — the only comma sits inside a string, right before `}`.
    let text = r#"{"a":"x,}"}"#;

    // Act
    let result = super::parse_json_lenient(text);

    // Assert
    assert_eq!(result, Ok(json!({"a": "x,}"})));
}

#[test]
fn parse_json_lenient_single_pass() {
    // Arrange — one pass drops the last comma before `]` and leaves `[1,]`,
    // which is still invalid (`sr_client.py:350-358`).
    let text = "[1,,]";

    // Act
    let result = super::parse_json_lenient(text);

    // Assert
    assert!(matches!(result, Err(ApiError::Protocol(_))));
}

#[test]
fn parse_json_strict_wins() {
    // Arrange — valid JSON that a string-blind comma stripper would corrupt.
    let text = r#"{"a": "x,}", "b": 2}"#;

    // Act
    let result = super::parse_json_lenient(text);

    // Assert
    assert_eq!(result, Ok(json!({"a": "x,}", "b": 2})));
}

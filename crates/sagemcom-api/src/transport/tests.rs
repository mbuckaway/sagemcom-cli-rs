// SPDX-License-Identifier: MIT

use std::net::SocketAddr;
use std::time::Duration;

use reqwest::Method;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::{
    Envelope, EnvelopeBody, HttpRequest, HttpResponse, ReqwestTransport, Transport, TransportError,
    WireAction,
};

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
        form: vec![("req".to_owned(), JSON_REQ.to_owned())],
        headers: Vec::new(),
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
    assert_eq!(
        response,
        HttpResponse {
            status: 200,
            body: b"ok".to_vec(),
        }
    );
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
        form: Vec::new(),
        headers: Vec::new(),
    };

    // Act
    let result = transport.execute(request).await;

    // Assert
    assert!(matches!(result, Err(TransportError::Connection(_))));
    Ok(())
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
        form: Vec::new(),
        headers: Vec::new(),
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

const LOGIN_ACTION_JSON: &str = r#"{"id":0,"method":"logIn","parameters":{"user":"admin","persistent":true,"session-options":{"nss":[{"name":"gtw","uri":"http://sagemcom.com/gateway-data"}],"language":"ident","context-flags":{"get-content-name":true,"local-time":true},"capability-depth":2,"capability-flags":{"name":true,"default-value":false,"restriction":true,"description":false},"time-format":"ISO_8601","write-only-string":"_XMO_WRITE_ONLY_","undefined-write-only-string":"_XMO_UNDEFINED_WRITE_ONLY_"}}}"#;

const AUTH_KEY: &str = "0123456789abcdef";

#[test]
fn test_wire_envelope_compact_matches_oracle()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let envelope = Envelope {
        request: EnvelopeBody {
            id: 0,
            session_id: 0,
            priority: true,
            actions: vec![WireAction::log_in("admin")],
            cnonce: 123_456,
            auth_key: AUTH_KEY.to_owned(),
        },
    };
    let expected = [
        r#"{"request":{"id":0,"session-id":0,"priority":true,"actions":["#,
        LOGIN_ACTION_JSON,
        r#"],"cnonce":123456,"auth-key":"0123456789abcdef"}}"#,
    ]
    .concat();

    // Act
    let form = envelope.to_form()?;

    // Assert
    assert_eq!(form, vec![("req".to_owned(), expected)]);
    Ok(())
}

#[test]
fn test_wire_login_action_matches_oracle() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let action = WireAction::log_in("admin");

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert
    assert_eq!(serialized, LOGIN_ACTION_JSON);
    let value: serde_json::Value = serde_json::from_str(&serialized)?;
    assert_eq!(value["parameters"]["user"], serde_json::json!("admin"));
    assert_eq!(value["parameters"]["persistent"], serde_json::json!(true));
    let session_options = value["parameters"]["session-options"]
        .as_object()
        .ok_or("session-options is an object")?;
    let keys = session_options
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        [
            "nss",
            "language",
            "context-flags",
            "capability-depth",
            "capability-flags",
            "time-format",
            "write-only-string",
            "undefined-write-only-string",
        ]
    );
    assert_eq!(
        value["parameters"]["session-options"]["capability-flags"],
        serde_json::json!({
            "name": true,
            "default-value": false,
            "restriction": true,
            "description": false,
        })
    );
    assert_eq!(
        value["parameters"]["session-options"]["context-flags"],
        serde_json::json!({"get-content-name": true, "local-time": true})
    );
    Ok(())
}

#[test]
fn test_wire_logout_action_is_minimal() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let action = WireAction::log_out();

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert
    assert_eq!(serialized, r#"{"id":0,"method":"logOut"}"#);
    Ok(())
}

#[test]
fn test_wire_get_value_action_has_options() -> Result<(), Box<dyn std::error::Error + Send + Sync>>
{
    // Arrange
    let action = WireAction::get_value("Device/DeviceInfo/SerialNumber");

    // Act
    let serialized = serde_json::to_string(&action)?;

    // Assert
    assert_eq!(
        serialized,
        r#"{"id":0,"method":"getValue","xpath":"Device/DeviceInfo/SerialNumber","options":{}}"#
    );
    let value: serde_json::Value = serde_json::from_str(&serialized)?;
    assert_eq!(value.get("parameters"), None);
    Ok(())
}

#[test]
fn test_wire_action_ids_are_baked_at_construction()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let login = WireAction::log_in("admin");
    let logout = WireAction::log_out();
    let value = WireAction::get_value("/x");
    let before = (login.id, logout.id, value.id);

    // Act
    serde_json::to_string(&login)?;
    serde_json::to_string(&logout)?;
    serde_json::to_string(&value)?;

    // Assert
    assert_eq!(before, (0, 0, 0));
    assert_eq!((login.id, logout.id, value.id), (0, 0, 0));
    Ok(())
}

#[test]
fn test_xpath_percent_encoding_uses_oracle_safe_set() {
    // Arrange
    let path = r#"/a-b_c.d~e[f]'g@h"i j€k?l&m"#;
    let expected = r#"/a-b_c.d~e[f]'g@h"i%20j%E2%82%ACk%3Fl%26m"#;

    // Act
    let action = WireAction::get_value(path);

    // Assert
    assert_eq!(action.xpath, Some(expected.to_owned()));
}

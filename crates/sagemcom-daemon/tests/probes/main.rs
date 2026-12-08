// SPDX-License-Identifier: MIT

//! Integration tests for the TCP and site probes.
//!
//! Every server listens on `127.0.0.1`; no test reaches a real network.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use sagemcom_daemon::probes::{sites_ok, tcp_reachable};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream};

/// Set the time one probe may take in these tests.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// Set the short timeout that proves the TCP connect is bounded.
const TCP_TIMEOUT: Duration = Duration::from_millis(100);

/// Set the short timeout that proves one HTTP request is bounded.
const REQUEST_TIMEOUT: Duration = Duration::from_millis(200);

/// Answer one request with a 200 and no body.
const HTTP_OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// Answer one request with a 500 and no body.
const HTTP_INTERNAL_ERROR: &str =
    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// Answer one request with a captive-portal page and a 200.
const HTTP_CAPTIVE_PORTAL: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 18\r\nConnection: close\r\n\r\n<html>login</html>";

/// Read one request head so the client sees a complete exchange.
async fn read_request_head(stream: &mut TcpStream) -> std::io::Result<()> {
    let mut request = Vec::new();
    let mut buffer = [0_u8; 512];
    loop {
        let bytes_read = stream.read(&mut buffer).await?;
        if bytes_read == 0 {
            return Ok(());
        }
        request.extend_from_slice(buffer.get(..bytes_read).unwrap_or_default());
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            return Ok(());
        }
    }
}

/// Write one raw response after the request head arrives.
async fn serve_request(mut stream: TcpStream, response: &'static str) -> std::io::Result<()> {
    read_request_head(&mut stream).await?;
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}

/// Bind a loopback server that answers `connections` requests with `response`.
async fn spawn_http_server(
    response: &'static str,
    connections: usize,
) -> std::io::Result<SocketAddr> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    let _server = tokio::spawn(async move {
        for _ in 0..connections {
            let Ok((stream, _peer)) = listener.accept().await else {
                continue;
            };
            let _handler = tokio::spawn(serve_request(stream, response));
        }
    });
    Ok(address)
}

/// Bind a loopback server that accepts one connection and never answers.
async fn spawn_silent_server() -> std::io::Result<SocketAddr> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    let _server = tokio::spawn(async move {
        if let Ok((stream, _peer)) = listener.accept().await {
            let _held = stream;
            std::future::pending::<()>().await;
        }
    });
    Ok(address)
}

/// Return a URL on a loopback port that no listener holds.
async fn unused_loopback_url() -> std::io::Result<String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(format!("http://127.0.0.1:{port}/"))
}

#[tokio::test]
async fn test_tcp_reachable_open_listener_returns_true() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();

    // Act
    let reachable = tcp_reachable("127.0.0.1", port, PROBE_TIMEOUT).await;

    // Assert
    assert!(reachable);
    Ok(())
}

#[tokio::test]
async fn test_tcp_reachable_closed_port_returns_false() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    drop(listener);

    // Act
    let reachable = tcp_reachable("127.0.0.1", port, PROBE_TIMEOUT).await;

    // Assert
    assert!(!reachable);
    Ok(())
}

#[tokio::test]
async fn test_tcp_reachable_connect_timeout_returns_false_without_panic()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the listener accepts one connection and never writes, so the
    // peer is silent. A second connection fills the one-slot listen queue, so
    // the probe connect cannot complete and must hit its timeout.
    let socket = TcpSocket::new_v4()?;
    socket.bind(SocketAddr::from(([127, 0, 0, 1], 0)))?;
    let listener = socket.listen(1)?;
    let port = listener.local_addr()?.port();
    let _first = TcpStream::connect(("127.0.0.1", port)).await?;
    let _accepted = listener.accept().await?.0;
    let _queued = TcpStream::connect(("127.0.0.1", port)).await?;
    let start = Instant::now();

    // Act
    let reachable = tcp_reachable("127.0.0.1", port, TCP_TIMEOUT).await;
    let elapsed = start.elapsed();

    // Assert — the timeout arm returns false, bounded and without a panic.
    assert!(!reachable);
    assert!(elapsed < Duration::from_secs(2), "took {elapsed:?}");
    Ok(())
}

#[tokio::test]
async fn test_sites_ok_one_success_among_failures_returns_true()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let live = spawn_http_server(HTTP_OK, 1).await?;
    let sites = vec![unused_loopback_url().await?, format!("http://{live}/")];

    // Act
    let ok = sites_ok(&sites, PROBE_TIMEOUT).await?;

    // Assert
    assert!(ok);
    Ok(())
}

#[tokio::test]
async fn test_sites_ok_all_fail_returns_false() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let sites = vec![unused_loopback_url().await?, unused_loopback_url().await?];

    // Act
    let ok = sites_ok(&sites, PROBE_TIMEOUT).await?;

    // Assert
    assert!(!ok);
    Ok(())
}

#[tokio::test]
async fn test_sites_ok_captive_portal_200_returns_true() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let server = spawn_http_server(HTTP_CAPTIVE_PORTAL, 1).await?;
    let sites = vec![format!("http://{server}/")];

    // Act
    let ok = sites_ok(&sites, PROBE_TIMEOUT).await?;

    // Assert
    assert!(ok);
    Ok(())
}

#[tokio::test]
async fn test_sites_ok_server_error_returns_false() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    let server = spawn_http_server(HTTP_INTERNAL_ERROR, 1).await?;
    let sites = vec![format!("http://{server}/")];

    // Act
    let ok = sites_ok(&sites, PROBE_TIMEOUT).await?;

    // Assert
    assert!(!ok);
    Ok(())
}

#[tokio::test]
async fn test_sites_ok_silent_server_request_timeout_returns_false()
-> Result<(), Box<dyn std::error::Error>> {
    // Arrange — the server accepts the connection and never answers, so the
    // request must hit its timeout and report a failed site, not panic.
    let server = spawn_silent_server().await?;
    let sites = vec![format!("http://{server}/")];
    let start = Instant::now();

    // Act
    let ok = sites_ok(&sites, REQUEST_TIMEOUT).await?;
    let elapsed = start.elapsed();

    // Assert
    assert!(!ok);
    assert!(elapsed < Duration::from_secs(2), "took {elapsed:?}");
    Ok(())
}

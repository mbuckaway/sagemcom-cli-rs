// SPDX-License-Identifier: MIT

//! Prove the transport separates a dropped connection from a refused port.

use std::net::SocketAddr;

use sagemcom_api::{HttpRequest, ReqwestTransport, Transport, TransportError};
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;

const ENDPOINT: &str = "/cgi/json-req";

fn post(address: SocketAddr) -> HttpRequest {
    HttpRequest {
        method: reqwest::Method::POST,
        url: format!("http://{address}{ENDPOINT}"),
        headers: Vec::new(),
        form: vec![("req".to_owned(), "{}".to_owned())],
    }
}

/// Accept one request, read it, then abort the connection without a reply.
async fn start_aborting_server() -> Result<SocketAddr, std::io::Error> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    tokio::spawn(async move {
        if let Ok((mut stream, _peer)) = listener.accept().await {
            let mut buffer = [0_u8; 4096];
            let _ = stream.read(&mut buffer).await;
            drop(stream);
        }
    });
    Ok(address)
}

#[tokio::test]
async fn retry_dropped_connection() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange
    let address = start_aborting_server().await?;
    let transport = ReqwestTransport::new()?;

    // Act
    let result = transport.execute(post(address)).await;

    // Assert
    assert!(
        matches!(result, Err(TransportError::Io(_))),
        "a dropped connection must be Io, got {result:?}"
    );
    Ok(())
}

#[tokio::test]
async fn retry_refused_connection() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Arrange: bind a port, then drop the listener so the port refuses.
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    drop(listener);
    let transport = ReqwestTransport::new()?;

    // Act
    let result = transport.execute(post(address)).await;

    // Assert
    assert!(
        matches!(result, Err(TransportError::Connect(_))),
        "a refused port must be Connect, got {result:?}"
    );
    Ok(())
}

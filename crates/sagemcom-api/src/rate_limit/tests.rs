// SPDX-License-Identifier: MIT

//! Unit tests for the API request limiter.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::Instant;

use super::RateLimited;
use crate::transport::{BoxFuture, HttpRequest, HttpResponse, Transport, TransportError};

/// Record the instant of each request that reaches the transport.
#[derive(Debug, Default, Clone)]
struct InstantRecorder {
    instants: Arc<Mutex<Vec<Instant>>>,
}

impl InstantRecorder {
    /// Return the instants of the executed requests, in order.
    fn instants(&self) -> Vec<Instant> {
        self.instants.lock().expect("instant recorder lock").clone()
    }
}

impl Transport for InstantRecorder {
    fn execute(
        &self,
        _request: HttpRequest,
    ) -> BoxFuture<'_, Result<HttpResponse, TransportError>> {
        self.instants
            .lock()
            .expect("instant recorder lock")
            .push(Instant::now());
        Box::pin(async {
            Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: Vec::new(),
            })
        })
    }
}

/// Build one request for the limiter to pass through.
fn request() -> HttpRequest {
    HttpRequest {
        method: reqwest::Method::GET,
        url: "http://192.168.1.1/".to_owned(),
        headers: Vec::new(),
        form: Vec::new(),
    }
}

#[tokio::test(start_paused = true)]
async fn test_rate_limited_transport_spaces_two_executes() {
    // Arrange
    let recorder = InstantRecorder::default();
    let limiter = RateLimited::new(recorder.clone(), Duration::from_millis(500));

    // Act
    limiter
        .execute(request())
        .await
        .expect("the first request succeeds");
    limiter
        .execute(request())
        .await
        .expect("the second request succeeds");

    // Assert
    let stamps = recorder.instants();
    assert_eq!(stamps.len(), 2);
    let mut instants = stamps.into_iter();
    let first = instants.next().expect("the first execute is recorded");
    let second = instants.next().expect("the second execute is recorded");
    assert_eq!(second - first, Duration::from_millis(500));
}

#[tokio::test(start_paused = true)]
async fn test_rate_limited_transport_zero_interval_passes_through() {
    // Arrange
    let recorder = InstantRecorder::default();
    let limiter = RateLimited::new(recorder.clone(), Duration::ZERO);

    // Act
    limiter
        .execute(request())
        .await
        .expect("the first request succeeds");
    limiter
        .execute(request())
        .await
        .expect("the second request succeeds");

    // Assert
    let stamps = recorder.instants();
    assert_eq!(stamps.len(), 2);
    let mut instants = stamps.into_iter();
    let first = instants.next().expect("the first execute is recorded");
    let second = instants.next().expect("the second execute is recorded");
    assert_eq!(second - first, Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn test_rate_limited_transport_serialises_concurrent_callers() {
    // Arrange — one admission seeds `last`, then three callers run as separate
    // tasks. A joined pair is polled in one task, so the first completes before
    // the second starts; separate tasks really contend for the mutex.
    let recorder = InstantRecorder::default();
    let limiter = Arc::new(RateLimited::new(
        recorder.clone(),
        Duration::from_millis(500),
    ));
    limiter
        .execute(request())
        .await
        .expect("the seeding request succeeds");

    // Act
    let first = tokio::spawn({
        let limiter = Arc::clone(&limiter);
        async move { limiter.execute(request()).await }
    });
    let second = tokio::spawn({
        let limiter = Arc::clone(&limiter);
        async move { limiter.execute(request()).await }
    });
    let third = tokio::spawn({
        let limiter = Arc::clone(&limiter);
        async move { limiter.execute(request()).await }
    });
    first
        .await
        .expect("the first spawned caller does not panic")
        .expect("the first concurrent request succeeds");
    second
        .await
        .expect("the second spawned caller does not panic")
        .expect("the second concurrent request succeeds");
    third
        .await
        .expect("the third spawned caller does not panic")
        .expect("the third concurrent request succeeds");

    // Assert — four admissions, each a full interval apart, so no two callers
    // were admitted at the same instant.
    let stamps = recorder.instants();
    assert_eq!(stamps.len(), 4);
    let spacings = stamps
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .collect::<Vec<_>>();
    assert_eq!(
        spacings,
        vec![
            Duration::from_millis(500),
            Duration::from_millis(500),
            Duration::from_millis(500),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn test_rate_limited_transport_skips_wait_when_the_interval_elapsed() {
    // Arrange
    let recorder = InstantRecorder::default();
    let limiter = RateLimited::new(recorder.clone(), Duration::from_millis(500));
    limiter
        .execute(request())
        .await
        .expect("the first request succeeds");
    tokio::time::advance(Duration::from_secs(1)).await;

    // Act
    limiter
        .execute(request())
        .await
        .expect("the second request succeeds");

    // Assert — a full second passed, so the limiter adds no wait.
    let stamps = recorder.instants();
    assert_eq!(stamps.len(), 2);
    let mut instants = stamps.into_iter();
    let first = instants.next().expect("the first execute is recorded");
    let second = instants.next().expect("the second execute is recorded");
    assert_eq!(second - first, Duration::from_secs(1));
}

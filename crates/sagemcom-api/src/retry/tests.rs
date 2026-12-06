// SPDX-License-Identifier: MIT

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{Clock, RetryPolicy, TokioClock, run};
use crate::transport::{BoxFuture, TransportError};

/// Record each delay so a test can prove the backoff sequence.
#[derive(Debug, Default)]
struct FakeClock {
    delays: Mutex<Vec<Duration>>,
}

impl FakeClock {
    fn delays(&self) -> Vec<Duration> {
        self.delays.lock().expect("fake clock lock").clone()
    }
}

impl Clock for FakeClock {
    fn sleep(&self, delay: Duration) -> BoxFuture<'_, ()> {
        self.delays.lock().expect("fake clock lock").push(delay);
        Box::pin(async {})
    }
}

/// Run one policy against a scripted error list and report what happened.
async fn run_with(
    policy: RetryPolicy,
    errors: Vec<TransportError>,
) -> (Result<(), TransportError>, usize, Vec<Duration>) {
    let clock = FakeClock::default();
    let attempts = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&attempts);
    let result = run(
        policy,
        &clock,
        || -> BoxFuture<'static, Result<(), TransportError>> {
            let index = seen.fetch_add(1, Ordering::SeqCst);
            let outcome = match errors.get(index) {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            };
            Box::pin(async move { outcome })
        },
    )
    .await;
    (result, attempts.load(Ordering::SeqCst), clock.delays())
}

fn seconds(delays: &[Duration]) -> Vec<u64> {
    delays.iter().map(Duration::as_secs).collect()
}

#[tokio::test]
async fn retry_policy_matrix() {
    // Arrange
    let connect = || TransportError::Connect("connection refused".to_owned());
    let io = || TransportError::Io("connection reset by peer".to_owned());
    let cases = [
        (RetryPolicy::Full, connect(), 5, vec![1, 2, 4, 8]),
        (RetryPolicy::Full, io(), 5, vec![1, 2, 4, 8]),
        (RetryPolicy::ConnectorOnly, connect(), 5, vec![1, 2, 4, 8]),
        (RetryPolicy::ConnectorOnly, io(), 1, vec![]),
        (RetryPolicy::None, connect(), 1, vec![]),
        (RetryPolicy::Full, TransportError::Timeout, 1, vec![]),
        (
            RetryPolicy::Full,
            TransportError::Tls("bad pem".to_owned()),
            1,
            vec![],
        ),
    ];

    // Act and Assert
    for (policy, error, expected_attempts, expected_delays) in cases {
        let (result, attempts, delays) = run_with(policy, vec![error; 5]).await;
        assert!(result.is_err(), "{policy:?} must return the last error");
        assert_eq!(attempts, expected_attempts, "{policy:?} attempt count");
        assert_eq!(seconds(&delays), expected_delays, "{policy:?} delays");
    }
}

#[tokio::test]
async fn retry_returns_the_last_error() {
    // Arrange: five distinct failures exhaust the retry budget.
    let errors = (1..=5)
        .map(|attempt| TransportError::Connect(format!("attempt {attempt}")))
        .collect();

    // Act
    let (result, attempts, delays) = run_with(RetryPolicy::Full, errors).await;

    // Assert
    assert_eq!(result, Err(TransportError::Connect("attempt 5".to_owned())));
    assert_eq!(attempts, 5);
    assert_eq!(seconds(&delays), vec![1, 2, 4, 8]);
}

#[tokio::test]
async fn retry_succeeds_after_two_connection_failures() {
    // Arrange
    let errors = vec![
        TransportError::Connect("first".to_owned()),
        TransportError::Connect("second".to_owned()),
    ];

    // Act
    let (result, attempts, delays) = run_with(RetryPolicy::Full, errors).await;

    // Assert
    assert_eq!(result, Ok(()));
    assert_eq!(attempts, 3);
    assert_eq!(seconds(&delays), vec![1, 2]);
}

#[tokio::test(start_paused = true)]
async fn tokio_clock_advances() {
    // Arrange
    let clock = TokioClock;
    let start = tokio::time::Instant::now();

    // Act
    clock.sleep(Duration::from_secs(1)).await;

    // Assert
    assert!(start.elapsed() >= Duration::from_secs(1));
}

// SPDX-License-Identifier: MIT

//! Retry one request under the oracle's three transport policies.

use std::future::Future;
use std::time::Duration;

use crate::transport::{BoxFuture, TransportError};

/// Select how often and for which failures one request is retried.
///
/// `Full` matches `__post` (`client.py:232-239`): five attempts on a connector
/// failure, an OS error, or a server disconnect. `ConnectorOnly` matches
/// `__post_once` (`client.py:241-251`): five attempts, but only when the request
/// never reached the wire. `None` matches the saltrouter client
/// (`sr_client.py:191-211`): one attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the REST and saltrouter caller of `ConnectorOnly` and `None` arrives with RE2"
    )
)]
pub(crate) enum RetryPolicy {
    /// Retry a connector failure, an I/O failure, and a server disconnect.
    Full,
    /// Retry only a failure to open the connection.
    ConnectorOnly,
    /// Make one attempt and never retry.
    None,
}

impl RetryPolicy {
    /// Return whether this policy retries the given transport failure.
    fn retries(self, error: &TransportError) -> bool {
        matches!(
            (self, error),
            (
                Self::Full,
                TransportError::Connect(_) | TransportError::Io(_)
            ) | (Self::ConnectorOnly, TransportError::Connect(_))
        )
    }

    /// Return how many retries follow the first attempt.
    fn max_retries(self) -> usize {
        match self {
            Self::None => 0,
            Self::Full | Self::ConnectorOnly => MAX_ATTEMPTS - 1,
        }
    }
}

/// Sleep between two attempts.
///
/// The trait injects the clock, so a unit test runs the whole backoff without
/// waiting. [`TokioClock`] is the production implementation.
pub(crate) trait Clock: Send + Sync {
    /// Wait for `delay`.
    fn sleep(&self, delay: Duration) -> BoxFuture<'_, ()>;
}

/// Sleep on the tokio timer.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct TokioClock;

impl Clock for TokioClock {
    fn sleep(&self, delay: Duration) -> BoxFuture<'_, ()> {
        Box::pin(tokio::time::sleep(delay))
    }
}

/// Run `attempt` under `policy` and return its first success or last failure.
///
/// The closure runs once per attempt, so the caller re-sends the same request
/// payload. A retryable failure waits on `clock` for the next backoff value.
/// `Timeout` and `Tls` are never retried.
pub(crate) async fn run<T, F, Fut>(
    policy: RetryPolicy,
    clock: &dyn Clock,
    mut attempt: F,
) -> Result<T, TransportError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, TransportError>>,
{
    let mut result = attempt().await;
    for retry_index in 0..policy.max_retries() {
        let retryable = matches!(&result, Err(error) if policy.retries(error));
        if !retryable {
            break;
        }
        if let Some(delay) = RETRY_DELAYS.get(retry_index) {
            clock.sleep(*delay).await;
        }
        result = attempt().await;
    }
    result
}

/// Set the attempt budget of `Full` and `ConnectorOnly` (`max_tries=5`).
const MAX_ATTEMPTS: usize = 5;

/// Set the backoff between attempts: 1, 2, 4 and 8 s (`backoff.expo` defaults).
const RETRY_DELAYS: [Duration; MAX_ATTEMPTS - 1] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];

#[cfg(test)]
mod tests;

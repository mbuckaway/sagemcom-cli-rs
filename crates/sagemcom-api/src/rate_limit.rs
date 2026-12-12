// SPDX-License-Identifier: MIT

//! Pace every modem API request through one transport wrapper.

use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::{Instant, sleep};

use crate::transport::{BoxFuture, HttpRequest, HttpResponse, Transport, TransportError};

/// Space each request at least `interval` after the previous admission.
///
/// The wrapper sits under [`Client`](crate::Client), so every request path —
/// legacy, REST, the log download and each retry attempt — obeys the limit.
/// The mutex is held across the sleep, so concurrent callers queue instead of
/// computing the same remainder. A zero interval passes every request straight
/// through without locking.
pub(crate) struct RateLimited<T> {
    /// Hold the transport that really sends the request.
    inner: T,
    /// Hold the minimum spacing; [`Duration::ZERO`] disables the limit.
    interval: Duration,
    /// Hold the instant of the last admitted request.
    last: Mutex<Option<Instant>>,
}

impl<T> RateLimited<T> {
    /// Wrap `inner` with the given minimum spacing.
    pub(crate) fn new(inner: T, interval: Duration) -> Self {
        Self {
            inner,
            interval,
            last: Mutex::new(None),
        }
    }

    /// Wait for the remainder of the interval and stamp the admission.
    async fn pace(&self) {
        if self.interval.is_zero() {
            return;
        }
        let mut last = self.last.lock().await;
        if let Some(previous) = *last
            && let Some(remaining) = self.interval.checked_sub(previous.elapsed())
        {
            sleep(remaining).await;
        }
        *last = Some(Instant::now());
    }
}

impl<T: Transport> Transport for RateLimited<T> {
    fn execute(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, TransportError>> {
        Box::pin(async move {
            self.pace().await;
            self.inner.execute(request).await
        })
    }
}

#[cfg(test)]
mod tests;

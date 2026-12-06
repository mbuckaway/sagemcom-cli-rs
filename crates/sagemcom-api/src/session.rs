// SPDX-License-Identifier: MIT

//! Track the legacy session id, server nonce and request id.

/// Hold the legacy session state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// Set the session id; 0 before login and -1 after legacy logout.
    pub id: i32,
    /// Set the server nonce returned by `logIn`.
    pub nonce: String,
    /// Set the request id counter; the next id is pre-incremented from -1.
    pub request_id: i64,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            id: 0,
            nonce: String::new(),
            request_id: -1,
        }
    }
}

impl Session {
    /// Return the next request id and advance the session.
    ///
    /// The oracle pre-increments from -1, so the first id is 0 and the
    /// counter never returns -1 (`client.py:155-157,293`).
    #[must_use]
    pub fn next_request_id(&mut self) -> i64 {
        self.request_id = self.request_id.saturating_add(1);
        self.request_id
    }

    /// Clear the session after a successful legacy logout (`client.py:583-585`).
    pub fn reset_after_logout(&mut self) {
        self.id = -1;
        self.nonce.clear();
        self.request_id = -1;
    }

    /// Clear the session after `XMO_INVALID_SESSION_ERR` (`client.py:279-283`).
    pub fn reset_after_invalid_session(&mut self) {
        self.id = 0;
        self.nonce.clear();
        self.request_id = -1;
    }
}

#[cfg(test)]
mod tests;

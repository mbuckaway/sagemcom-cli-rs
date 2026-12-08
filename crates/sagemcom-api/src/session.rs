// SPDX-License-Identifier: MIT

//! Track the legacy session id, server nonce, request id and REST cookies.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Cap one absorbed cookie name at 256 bytes.
const MAX_COOKIE_NAME_LEN: usize = 256;

/// Cap one absorbed cookie value at 4096 bytes.
const MAX_COOKIE_VALUE_LEN: usize = 4096;

/// Cap the cookie map at 32 entries.
const MAX_COOKIES: usize = 32;

/// Select the active API family.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ApiMode {
    /// Use the legacy `/cgi/json-req` endpoint.
    #[default]
    Legacy,
    /// Use the REST `/api/v1` endpoints.
    Rest,
    /// Try the legacy API first and fall back to REST for a REST-only firmware
    /// (`client.py:90,544-573`).
    Auto,
}

/// Hold the REST cookies in insertion order.
///
/// A later insert of one name replaces its value. `Debug` prints the names
/// only, because a cookie value is a session credential.
#[derive(Clone, Default, Eq, PartialEq)]
pub(crate) struct CookieMap(Vec<(String, String)>);

impl fmt::Debug for CookieMap {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_list()
            .entries(self.0.iter().map(|(name, _)| name))
            .finish()
    }
}

impl CookieMap {
    /// Return the value stored under `name`.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(stored, _)| stored == name)
            .map(|(_, value)| value.as_str())
    }

    /// Insert one cookie, replacing the value of an existing name.
    pub(crate) fn insert(&mut self, name: &str, value: &str) {
        if let Some((_, stored)) = self.0.iter_mut().find(|(stored, _)| stored == name) {
            stored.clear();
            stored.push_str(value);
            return;
        }
        self.0.push((name.to_owned(), value.to_owned()));
    }

    /// Absorb one `Set-Cookie` header per entry.
    ///
    /// Only the `name=value` pair before the first `;` is kept. An entry with
    /// no `=` or no name is skipped rather than stored (`client.py:100-127`).
    /// A name longer than `MAX_COOKIE_NAME_LEN`, a value longer than
    /// `MAX_COOKIE_VALUE_LEN` and any entry past `MAX_COOKIES` are skipped,
    /// so a hostile reply cannot grow the map without bound.
    pub(crate) fn absorb(&mut self, set_cookie: &[&str]) {
        for entry in set_cookie {
            if self.0.len() >= MAX_COOKIES {
                break;
            }
            let Some((name, value)) = parse_cookie(entry) else {
                continue;
            };
            if name.len() > MAX_COOKIE_NAME_LEN || value.len() > MAX_COOKIE_VALUE_LEN {
                continue;
            }
            self.insert(name, value);
        }
    }

    /// Render the stored cookies as one `Cookie` header value.
    ///
    /// The pairs keep their insertion order: `"a=1; b=2"`. The result is
    /// `None` when the map is empty.
    #[must_use]
    pub(crate) fn header(&self) -> Option<String> {
        if self.0.is_empty() {
            return None;
        }
        Some(
            self.0
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join("; "),
        )
    }

    /// Return the number of stored cookies.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    /// Return whether no cookie is stored.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Return one iterator over the stored name/value pairs.
    #[cfg(test)]
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
    }
}

/// Parse `name=value` from one `Set-Cookie` entry.
fn parse_cookie(entry: &str) -> Option<(&str, &str)> {
    let (name, value) = entry.split_once('=')?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    Some((
        name,
        value.split_once(';').map_or(value, |(head, _)| head).trim(),
    ))
}

/// Hold the legacy session fields that the CLI cache persists.
///
/// `Debug` prints the session id and the server nonce as `<redacted>`, because
/// both are session credentials; the request id is visible.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionState {
    /// Set the legacy session id; `0` means no session.
    pub session_id: i32,
    /// Set the server nonce returned by `logIn`.
    pub nonce: String,
    /// Set the request id of the last legacy request.
    pub request_id: i64,
}

impl fmt::Debug for SessionState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SessionState")
            .field("session_id", &"<redacted>")
            .field("nonce", &"<redacted>")
            .field("request_id", &self.request_id)
            .finish()
    }
}

/// Hold the session state shared by the legacy and REST paths.
///
/// Every field is private; the accessors and the transition methods keep the
/// state machine in one place. `Debug` prints the id and nonce as
/// `<redacted>`, because both are session credentials.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct Session {
    /// Set the session id; 0 before login and -1 after legacy logout.
    id: i32,
    /// Set the server nonce returned by `logIn`.
    nonce: String,
    /// Set the request id counter; the next id is pre-incremented from -1.
    request_id: i64,
    /// Set the active API family.
    mode: ApiMode,
    /// Set the REST cookies; a legacy session never stores one.
    cookies: CookieMap,
}

impl fmt::Debug for Session {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Session")
            .field("id", &"<redacted>")
            .field("nonce", &"<redacted>")
            .field("request_id", &self.request_id)
            .field("mode", &self.mode)
            .field("cookies", &self.cookies)
            .finish()
    }
}

impl Default for Session {
    fn default() -> Self {
        Self {
            id: 0,
            nonce: String::new(),
            request_id: -1,
            mode: ApiMode::Legacy,
            cookies: CookieMap::default(),
        }
    }
}

impl Session {
    /// Return the session id.
    #[must_use]
    pub(crate) fn id(&self) -> i32 {
        self.id
    }

    /// Return the server nonce.
    #[must_use]
    pub(crate) fn nonce(&self) -> &str {
        &self.nonce
    }

    /// Return the request id of the last request.
    #[must_use]
    pub(crate) fn request_id(&self) -> i64 {
        self.request_id
    }

    /// Return the active API family.
    #[must_use]
    pub(crate) fn mode(&self) -> ApiMode {
        self.mode
    }

    /// Return the stored REST cookies.
    #[must_use]
    pub(crate) fn cookies(&self) -> &CookieMap {
        &self.cookies
    }

    /// Store the session id and nonce from a successful `logIn` (`client.py:315-360`).
    pub(crate) fn store_login(&mut self, id: i32, nonce: &str) {
        self.id = id;
        self.nonce.clear();
        self.nonce.push_str(nonce);
    }

    /// Replace the session with one persisted by the CLI cache.
    ///
    /// The stored cookies are dropped, because a restored cache entry holds
    /// only the legacy id, nonce and request counter.
    pub(crate) fn restore(&mut self, state: SessionState) {
        self.id = state.session_id;
        self.nonce = state.nonce;
        self.request_id = state.request_id;
        self.cookies = CookieMap::default();
    }

    /// Select the API family used by the next request.
    pub(crate) fn set_mode(&mut self, mode: ApiMode) {
        self.mode = mode;
    }

    /// Accept one REST cookie; a legacy session ignores it (`client.py:100-127`).
    #[cfg(test)]
    pub(crate) fn accept_cookie(&mut self, name: &str, value: &str) {
        if self.mode == ApiMode::Rest {
            self.cookies.insert(name, value);
        }
    }

    /// Absorb the `Set-Cookie` headers of one REST reply.
    ///
    /// The cookie policy matches the oracle's `unsafe` cookie jar: REST accepts
    /// a cookie set by an IP literal, legacy ignores the same header
    /// (`client.py:100-127`).
    pub(crate) fn absorb_cookies(&mut self, set_cookie: &[&str]) {
        if self.mode == ApiMode::Rest {
            self.cookies.absorb(set_cookie);
        }
    }

    /// Return the next request id and advance the session.
    ///
    /// The oracle pre-increments from -1, so the first id is 0 in both modes
    /// (`client.py:155-157,293`). The saltrouter compat mode wraps back to 1
    /// after the 32-bit maximum (`sr_client.py:191-194`).
    #[must_use]
    pub(crate) fn next_request_id(&mut self, saltrouter: bool) -> i64 {
        self.request_id = crate::auth::next_request_id(self.request_id, saltrouter);
        self.request_id
    }

    /// Clear the session after a successful logout (`client.py:583-585`).
    ///
    /// A logout also drops every stored REST cookie; an invalid session keeps
    /// them, because the caller re-logs in with the same jar.
    pub(crate) fn reset_after_logout(&mut self) {
        self.id = -1;
        self.nonce.clear();
        self.request_id = -1;
        self.cookies = CookieMap::default();
    }

    /// Clear the session after `XMO_INVALID_SESSION_ERR` (`client.py:279-283`).
    pub(crate) fn reset_after_invalid_session(&mut self) {
        self.id = 0;
        self.nonce.clear();
        self.request_id = -1;
    }

    /// Clear the login used to probe the encryption method (`client.py:618-622`).
    ///
    /// A successful probe logs in only to learn which method the firmware
    /// accepts, so the probe's session id, server nonce and request counter are
    /// discarded before the caller issues its real login.
    pub(crate) fn reset_after_login_probe(&mut self) {
        self.id = 0;
        self.nonce.clear();
        self.request_id = -1;
    }
}

#[cfg(test)]
mod tests;

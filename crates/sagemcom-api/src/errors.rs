// SPDX-License-Identifier: MIT

//! Provide the typed API error and its oracle mappings.

use crate::transport::TransportError;

/// Report a successful request description (`const.py:11`).
pub(crate) const XMO_REQUEST_NO_ERR: &str = "XMO_REQUEST_NO_ERR";
/// Report a successful request description that some firmware sends (`client.py:267`).
pub(crate) const XMO_OK_DESCRIPTION: &str = "Ok";
/// Report an invalid session (`client.py:279`).
pub(crate) const XMO_INVALID_SESSION_ERR: &str = "XMO_INVALID_SESSION_ERR";
/// Report that the request failed and an action carries the cause.
pub(crate) const XMO_REQUEST_ACTION_ERR: &str = "XMO_REQUEST_ACTION_ERR";
/// Report that an action succeeded.
pub(crate) const XMO_NO_ERR: &str = "XMO_NO_ERR";
/// Report a failed authentication.
pub(crate) const XMO_AUTHENTICATION_ERR: &str = "XMO_AUTHENTICATION_ERR";
/// Report an access restriction.
pub(crate) const XMO_ACCESS_RESTRICTION_ERR: &str = "XMO_ACCESS_RESTRICTION_ERR";
/// Report a non-writable parameter.
pub(crate) const XMO_NON_WRITABLE_PARAMETER_ERR: &str = "XMO_NON_WRITABLE_PARAMETER_ERR";
/// Report an invalid path.
pub(crate) const XMO_INVALID_PATH_ERR: &str = "XMO_INVALID_PATH_ERR";
/// Report an unknown path.
pub(crate) const XMO_UNKNOWN_PATH_ERR: &str = "XMO_UNKNOWN_PATH_ERR";
/// Report that the maximum session count is reached.
pub(crate) const XMO_MAX_SESSION_COUNT_ERR: &str = "XMO_MAX_SESSION_COUNT_ERR";
/// Report that the router locked logins after too many attempts.
pub(crate) const XMO_LOGIN_RETRY_ERR: &str = "XMO_LOGIN_RETRY_ERR";
/// Report that the router ended the session by timeout
/// (`saltrouter_cli/client.py:33`).
pub(crate) const XMO_SESSION_TIMEOUT_ERR: &str = "XMO_SESSION_TIMEOUT_ERR";
/// Report that the router ended the session by logout
/// (`saltrouter_cli/client.py:34`).
pub(crate) const XMO_SESSION_LOGOUT_ERR: &str = "XMO_SESSION_LOGOUT_ERR";
/// Report that the router rejected the request id
/// (`saltrouter_cli/client.py:38`).
pub(crate) const XMO_REQUEST_ID_ERR: &str = "XMO_REQUEST_ID_ERR";

/// Set the numeric invalid-session code (`saltrouter_cli/client.py:32`).
pub(crate) const XMO_INVALID_SESSION_CODE: i64 = 16_777_219;
/// Set the numeric session-timeout code (`saltrouter_cli/client.py:33`).
pub(crate) const XMO_SESSION_TIMEOUT_CODE: i64 = 16_777_220;
/// Set the numeric session-logout code (`saltrouter_cli/client.py:34`).
pub(crate) const XMO_SESSION_LOGOUT_CODE: i64 = 16_777_221;
/// Set the numeric bad-request-id code (`saltrouter_cli/client.py:38`).
pub(crate) const XMO_REQUEST_ID_CODE: i64 = 16_777_233;

/// Report one router failure with the oracle's `XmoError` fields.
///
/// The oracle emits the raw description plus the numeric `code` and the
/// `xpath` when the reply carries them (`saltrouter_cli/client.py:67-77`;
/// `cli.py:218-220`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouterError {
    /// Set the raw router description, such as `XMO_UNKNOWN_PATH_ERR`.
    pub description: String,
    /// Set the numeric XMO code; absent when the reply carries none.
    pub code: Option<i64>,
    /// Set the xpath that the failing action addressed; absent for a
    /// request-level error or an action without an xpath.
    pub xpath: Option<String>,
}

impl std::fmt::Display for RouterError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.description)
    }
}

/// Report one API failure with a typed variant.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ApiError {
    /// Report a failed authentication.
    #[error("{0}")]
    Authentication(String),
    /// Report an access restriction on the current user.
    #[error("{0}")]
    AccessRestriction(String),
    /// Report a parameter that cannot be written.
    #[error("{0}")]
    NonWritableParameter(String),
    /// Report a path that does not exist.
    #[error("{0}")]
    UnknownPath(String),
    /// Report that the maximum session count is reached.
    #[error("maximum session count reached")]
    MaximumSessionCount,
    /// Report that the router locked logins after too many attempts.
    #[error("{0}")]
    LoginRetry(String),
    /// Report that the router invalidated the session.
    #[error("{0}")]
    InvalidSession(String),
    /// Report a missing or rejected session.
    #[error("{0}")]
    Unauthorized(String),
    /// Report that the host does not expose the legacy API.
    #[error("{0}")]
    UnsupportedHost(String),
    /// Report a request the host rejected.
    #[error("{0}")]
    BadRequest(String),
    /// Report an unrecognised reply or status.
    #[error("{0}")]
    Unknown(String),
    /// Report a failed connection.
    #[error("connection failed: {0}")]
    Connection(String),
    /// Report that the request exceeded the total timeout.
    #[error("request timed out")]
    Timeout,
    /// Report that the login request timed out (`client.py:350-357`).
    #[error("login timed out")]
    LoginTimeout,
    /// Report a failed TLS setup.
    #[error("tls error: {0}")]
    Tls(String),
    /// Report a reply the client could not decode or understand.
    #[error("{0}")]
    Protocol(String),
    /// Report a router reply error with its code and xpath (`cli.py:218-220`).
    #[error("{0}")]
    Router(RouterError),
    /// Report a legacy-only method called while REST is active (`client.py:587-592`).
    #[error("not supported in REST mode: {0}")]
    NotSupportedInRest(String),
}

impl ApiError {
    /// Return whether the error rejects the caller's credentials or session.
    ///
    /// The oracle makes `AuthenticationException` a subclass of
    /// `UnauthorizedException` (`exceptions.py:30`); Rust has no inheritance,
    /// so this predicate covers both variants.
    #[must_use]
    pub fn is_unauthorized(&self) -> bool {
        matches!(self, Self::Authentication(_) | Self::Unauthorized(_))
    }

    /// Return whether a failed call must re-login and retry once.
    ///
    /// The oracle's auth layer retries `AuthenticationException`,
    /// `LoginRetryErrorException`, `LoginTimeoutException` and
    /// `InvalidSessionException` (`client.py:653-663`). A connection failure,
    /// a timeout, a TLS failure, an unknown path and a plain `Unauthorized`
    /// are not in that tuple, so they propagate without a re-login.
    #[must_use]
    pub fn is_relogin_trigger(&self) -> bool {
        matches!(
            self,
            Self::Authentication(_)
                | Self::LoginRetry(_)
                | Self::LoginTimeout
                | Self::InvalidSession(_)
        )
    }
}

/// Return whether a request-level error ends the session.
///
/// Match the numeric `reply.error.code` first
/// (`saltrouter_cli/client.py:43-48`), because a reply may carry both a code
/// and a description. When the code is absent, fall back to the four
/// descriptions, because some firmware sends only the description
/// (`fixtures/python-sagemcom-api/login_invalid_session.json`).
#[must_use]
pub(crate) fn is_session_error(code: Option<i64>, description: &str) -> bool {
    match code {
        Some(code) => matches!(
            code,
            XMO_INVALID_SESSION_CODE
                | XMO_SESSION_TIMEOUT_CODE
                | XMO_SESSION_LOGOUT_CODE
                | XMO_REQUEST_ID_CODE
        ),
        None => matches!(
            description,
            XMO_INVALID_SESSION_ERR
                | XMO_SESSION_TIMEOUT_ERR
                | XMO_SESSION_LOGOUT_ERR
                | XMO_REQUEST_ID_ERR
        ),
    }
}

/// Map a poisoned lock to a protocol error, because a panic held the lock.
impl<T> From<std::sync::PoisonError<T>> for ApiError {
    fn from(_: std::sync::PoisonError<T>) -> Self {
        Self::Protocol("lock poisoned".to_owned())
    }
}

/// Select the status table that belongs to one API generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusMode {
    /// Use the legacy CGI status map (`client.py:256-264`).
    Legacy,
    /// Use the REST status map (`client.py:385-402`).
    Rest,
}

/// Map a non-success HTTP status through the shared status table.
///
/// The reply body is carried verbatim. REST treats 401 and 403 as
/// `Unauthorized`, while the legacy CGI endpoint reports them as `Unknown`
/// (`client.py:256-264,385-402`).
#[must_use]
fn from_status(status: u16, body: &str, mode: StatusMode) -> ApiError {
    match (mode, status) {
        (StatusMode::Rest, 401 | 403) => ApiError::Unauthorized(body.to_owned()),
        (StatusMode::Legacy | StatusMode::Rest, 400) => ApiError::BadRequest(body.to_owned()),
        (StatusMode::Legacy | StatusMode::Rest, 404) => ApiError::UnsupportedHost(body.to_owned()),
        (StatusMode::Legacy | StatusMode::Rest, _) => ApiError::Unknown(body.to_owned()),
    }
}

/// Map a legacy HTTP status to its oracle error (`client.py:256-264`).
///
/// A legacy 401 is not `Unauthorized`: the legacy oracle maps every status
/// other than 400 and 404 to `UnknownException`.
#[must_use]
pub(crate) fn from_legacy_status(status: u16, body: &str) -> ApiError {
    from_status(status, body, StatusMode::Legacy)
}

/// Map a REST HTTP status to its oracle error (`client.py:385-402`).
///
/// REST 200 and 204 are successes and never reach this function. A REST 401
/// or 403 is `Unauthorized`, unlike the legacy map.
#[must_use]
pub(crate) fn from_rest_status(status: u16, body: &str) -> ApiError {
    from_status(status, body, StatusMode::Rest)
}

/// Map an error description to its typed variant.
///
/// The map follows `action_error_exception_handler.py:74-92`, with one added
/// arm: each of the four session descriptions returns [`ApiError::InvalidSession`],
/// so a terminal session error stays a re-login-triggering typed variant instead
/// of degrading to `Unknown`.
#[must_use]
pub(crate) fn from_error_description(description: &str) -> ApiError {
    match description {
        XMO_AUTHENTICATION_ERR => ApiError::Authentication(description.to_owned()),
        XMO_ACCESS_RESTRICTION_ERR => ApiError::AccessRestriction(description.to_owned()),
        XMO_NON_WRITABLE_PARAMETER_ERR => ApiError::NonWritableParameter(description.to_owned()),
        XMO_INVALID_PATH_ERR | XMO_UNKNOWN_PATH_ERR => {
            ApiError::UnknownPath(description.to_owned())
        }
        XMO_INVALID_SESSION_ERR
        | XMO_SESSION_TIMEOUT_ERR
        | XMO_SESSION_LOGOUT_ERR
        | XMO_REQUEST_ID_ERR => ApiError::InvalidSession(description.to_owned()),
        XMO_MAX_SESSION_COUNT_ERR => ApiError::MaximumSessionCount,
        XMO_LOGIN_RETRY_ERR => ApiError::LoginRetry(description.to_owned()),
        _ => ApiError::Unknown(description.to_owned()),
    }
}

/// Map a transport failure to its typed variant.
#[must_use]
pub(crate) fn from_transport(error: &TransportError) -> ApiError {
    match error {
        TransportError::Connect(message) | TransportError::Io(message) => {
            ApiError::Connection(message.clone())
        }
        TransportError::Timeout => ApiError::Timeout,
        TransportError::Tls(message) => ApiError::Tls(message.clone()),
    }
}

#[cfg(test)]
mod tests;

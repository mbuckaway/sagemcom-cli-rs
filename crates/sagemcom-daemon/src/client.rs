// SPDX-License-Identifier: MIT

//! Define the modem-client seam and classify a login failure.
//!
//! The trait sits at the network boundary, so a unit test replaces it with a
//! recording client and never opens a connection (`DESIGN.md` §10.6).

use sagemcom_api::{ApiError, BoxFuture, Client, Transport, WanStatus};

/// Classify the failure of one login attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginFailure {
    /// Report a rejected credential or an expired session.
    Auth,
    /// Report that no connection could be made.
    Network,
    /// Report any other failure that leaves the modem unusable.
    Unreachable,
}

/// Send the daemon's modem calls through one client.
///
/// Each method takes `&mut self` and returns a boxed future, because the API
/// client is `Send` but not `Sync`, and the daemon owns it in one task.
pub trait ModemClient: Send {
    /// Log in with the configured credentials.
    ///
    /// # Errors
    ///
    /// Return an auth or session error, such as [`ApiError::Authentication`]
    /// or [`ApiError::InvalidSession`], when the credentials or session are
    /// rejected. Return a transport error, such as [`ApiError::Connection`],
    /// [`ApiError::Timeout`] or [`ApiError::Tls`], when the modem cannot be
    /// reached.
    fn login(&mut self) -> BoxFuture<'_, Result<(), ApiError>>;

    /// End the session.
    ///
    /// # Errors
    ///
    /// Return an auth or session error, such as [`ApiError::InvalidSession`]
    /// or [`ApiError::Unauthorized`], when the session is already gone. Return
    /// a transport error when the modem cannot be reached.
    fn logout(&mut self) -> BoxFuture<'_, Result<(), ApiError>>;

    /// Read the WAN status.
    ///
    /// # Errors
    ///
    /// Return an auth or session error when the session expired; the daemon
    /// re-logs in and counts nothing. Return [`ApiError::NotSupportedInRest`]
    /// or [`ApiError::UnknownPath`] when the firmware has no WAN status; the
    /// caller reads that as an unknown WAN, not a fault. Return a transport
    /// error when the call fails.
    fn wan_status(&mut self) -> BoxFuture<'_, Result<WanStatus, ApiError>>;

    /// Reboot the modem.
    ///
    /// # Errors
    ///
    /// Return an auth or session error when the credentials or session are
    /// rejected. Return a transport error when the request cannot be
    /// completed; a failed reboot is reported once and never retried.
    fn reboot(&mut self) -> BoxFuture<'_, Result<(), ApiError>>;
}

impl<T: Transport> ModemClient for Client<T> {
    fn login(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(Client::login(self))
    }

    fn logout(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(Client::logout(self))
    }

    fn wan_status(&mut self) -> BoxFuture<'_, Result<WanStatus, ApiError>> {
        Box::pin(Client::get_wan_status(self))
    }

    fn reboot(&mut self) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { Client::reboot(self).await.map(|_value| ()) })
    }
}

/// Classify one login error into the three startup outcomes.
///
/// A rejected credential or an expired session is [`LoginFailure::Auth`]. A
/// connection, timeout or TLS failure is [`LoginFailure::Network`]. Every
/// other failure, such as a protocol error, is [`LoginFailure::Unreachable`].
/// Only [`LoginFailure::Auth`] selects exit 3; the other two select exit 5.
#[must_use]
pub fn classify_login_error(error: &ApiError) -> LoginFailure {
    if error.is_relogin_trigger() {
        return LoginFailure::Auth;
    }
    if matches!(
        error,
        ApiError::Connection(_) | ApiError::Timeout | ApiError::Tls(_)
    ) {
        return LoginFailure::Network;
    }
    LoginFailure::Unreachable
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: MIT

//! Hold a secret string that never prints its value.

use std::fmt;

/// Hold a secret string that keeps its value out of `Debug` output.
///
/// The type has no `Serialize` or `Deserialize` implementation, so no code
/// path can write the secret to a document by accident. The accessors name the
/// read explicitly.
#[derive(Clone, PartialEq, Eq)]
pub struct HiddenString(String);

impl HiddenString {
    /// Return the hidden value as a string slice.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Consume the wrapper and return the hidden value.
    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }

    /// Return whether the hidden value is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<String> for HiddenString {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for HiddenString {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl fmt::Debug for HiddenString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("HiddenString(***)")
    }
}

#[cfg(test)]
mod tests;

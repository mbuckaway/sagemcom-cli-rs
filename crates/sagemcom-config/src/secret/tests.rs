// SPDX-License-Identifier: MIT

//! Unit tests for the hidden secret string.

use super::HiddenString;

#[test]
fn test_secret_new_value_is_not_empty() {
    // Arrange
    let secret = HiddenString::from("s3cret");

    // Act
    let empty = secret.is_empty();

    // Assert
    assert!(!empty);
}

#[test]
fn test_secret_empty_value_is_empty() {
    // Arrange
    let secret = HiddenString::from("");

    // Act
    let empty = secret.is_empty();

    // Assert
    assert!(empty);
}

#[test]
fn test_secret_expose_returns_the_inner_value() {
    // Arrange
    let secret = HiddenString::from("s3cret");

    // Act
    let value = secret.expose();

    // Assert
    assert_eq!(value, "s3cret");
}

#[test]
fn test_secret_into_inner_returns_the_inner_value() {
    // Arrange
    let secret = HiddenString::from("s3cret");

    // Act
    let value = secret.into_inner();

    // Assert
    assert_eq!(value, "s3cret");
}

#[test]
fn test_secret_clone_keeps_the_same_value() {
    // Arrange
    let secret = HiddenString::from("s3cret");

    // Act
    let clone = secret.clone();

    // Assert
    assert_eq!(clone, secret);
}

#[test]
fn test_secret_equality_compares_inner_values() {
    // Arrange
    let left = HiddenString::from("s3cret");
    let right = HiddenString::from("s3cret");

    // Act
    let equal = left == right;

    // Assert
    assert!(equal);
}

#[test]
fn test_secret_equality_rejects_different_values() {
    // Arrange
    let left = HiddenString::from("s3cret");
    let right = HiddenString::from("other");

    // Act
    let equal = left == right;

    // Assert
    assert!(!equal);
}

#[test]
fn test_secret_debug_prints_the_marker() {
    // Arrange
    let secret = HiddenString::from("s3cret");

    // Act
    let text = format!("{secret:?}");

    // Assert
    assert_eq!(text, "HiddenString(***)");
}

#[test]
fn test_secret_debug_omits_the_value() {
    // Arrange
    let secret = HiddenString::from("s3cret");

    // Act
    let text = format!("{secret:?}");

    // Assert
    assert!(!text.contains("s3cret"));
}

#[test]
fn test_secret_debug_of_empty_still_prints_the_marker() {
    // Arrange
    let secret = HiddenString::from("");

    // Act
    let text = format!("{secret:?}");

    // Assert
    assert_eq!(text, "HiddenString(***)");
}

// SPDX-License-Identifier: MIT

#[test]
fn test_daemon_package_is_named_for_the_binary() {
    // Arrange
    let expected = "sagemcom-daemon";

    // Act
    let actual = env!("CARGO_PKG_NAME");

    // Assert
    assert_eq!(actual, expected);
}

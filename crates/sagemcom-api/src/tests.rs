// SPDX-License-Identifier: MIT

#[test]
fn test_workspace_manifest_names_the_api_crate() {
    // Arrange
    let expected = "sagemcom-api";

    // Act
    let actual = env!("CARGO_PKG_NAME");

    // Assert
    assert_eq!(actual, expected);
}

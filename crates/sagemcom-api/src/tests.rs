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

#[cfg(test)]
mod ci_smoke_negative {
    #[test]
    fn deliberate_failure_proves_the_gate() {
        assert_eq!(1, 2, "this test must fail so the gate is observed red");
    }
}

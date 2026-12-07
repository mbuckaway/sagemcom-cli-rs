// SPDX-License-Identifier: MIT

//! Kani harnesses for the legacy key walker.
//!
//! The scheduled verification lane is owned by RE15.
//! `.github/workflows/kani.yml` does not exist in the repository yet.

use crate::models::decamelize_key;

/// Set the longest symbolic key the harness explores.
const KEY_BOUND: usize = 8;

#[kani::proof]
fn decamelize_shape() {
    let key: String = kani::any_where(|candidate: &String| candidate.len() <= KEY_BOUND);
    let output = decamelize_key(&key);
    // A whitespace-only key strips to the empty string, exactly like the
    // pinned `_is_none`. Every key with a visible character keeps at least one.
    let has_visible_character = key.chars().any(|character| !character.is_whitespace());
    kani::assert(
        output.is_empty() == !has_visible_character,
        "the walker keeps a visible key and never invents one",
    );
}

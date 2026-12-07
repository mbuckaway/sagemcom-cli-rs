// SPDX-License-Identifier: MIT

//! Normalise legacy reply keys with the pinned pyhumps 3.8.0 walker.
//!
//! [`decamelize_key`] reproduces `humps.decamelize` and [`decamelize`] applies
//! it to every object key in one legacy action value at any depth
//! (`client.py:228`). The literal outputs are pinned by
//! `docs/spikes/03-pyhumps.md` §3.
//!
//! The `#[cfg(kani)]` harness in `kani.rs` runs in the scheduled verification
//! lane. `.github/workflows/kani.yml` does not exist in the repository yet;
//! RE15 owns that lane.

use serde_json::{Map, Value};

#[cfg(kani)]
mod kani;

#[cfg(test)]
mod tests;

/// Convert one legacy wire key to the `snake_case` name pyhumps 3.8.0 produces.
///
/// The steps match the vendored `humps.main.decamelize`: strip whitespace,
/// return an all-uppercase or all-numeric key unchanged, fix each acronym run,
/// then separate words and lower-case the result.
#[must_use]
pub(crate) fn decamelize_key(key: &str) -> String {
    let cleaned: String = key
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    if is_upper(&cleaned) || is_numeric(&cleaned) {
        return key.to_owned();
    }
    separate_words(&fix_abbreviations(&cleaned)).to_lowercase()
}

/// Rename every object key in one legacy value, at every depth.
///
/// Object maps are rebuilt in order. When two wire keys rename to one name,
/// the later value wins at the earlier position, matching a Python dict
/// comprehension. Arrays recurse into each element; scalar values are
/// untouched.
pub(crate) fn decamelize(value: &mut Value) {
    match value {
        Value::Object(object) => {
            let entries = std::mem::take(object);
            let mut renamed = Map::with_capacity(entries.len());
            for (key, mut child) in entries {
                decamelize(&mut child);
                renamed.insert(decamelize_key(&key), child);
            }
            *object = renamed;
        }
        Value::Array(items) => {
            for item in items {
                decamelize(item);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// Return whether Python's `str.isupper` holds for the stripped key.
///
/// At least one cased character must exist and no character may be lowercase.
fn is_upper(text: &str) -> bool {
    let mut has_cased = false;
    for character in text.chars() {
        if character.is_lowercase() {
            return false;
        }
        if character.is_uppercase() {
            has_cased = true;
        }
    }
    has_cased
}

/// Return whether Python's `str.isnumeric` holds for the stripped key.
fn is_numeric(text: &str) -> bool {
    !text.is_empty() && text.chars().all(char::is_numeric)
}

/// Rewrite each acronym run the way `_fix_abbreviations` does.
///
/// The pinned class is `[A-Z\d]`. Modem keys are ASCII, so this walker tests
/// the ASCII spellings of the uppercase letter and the digit.
fn fix_abbreviations(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut output = String::with_capacity(text.len());
    let mut index = 0;
    while index < characters.len() {
        let Some(&character) = characters.get(index) else {
            break;
        };
        if !is_acronym_char(character) {
            output.push(character);
            index += 1;
            continue;
        }
        let run_start = index;
        while characters
            .get(index)
            .is_some_and(|&character| is_acronym_char(character))
        {
            index += 1;
        }
        let run_end = index;
        // The greedy run fails the lookahead when a non-acronym character
        // follows. The regex then backtracks to all but the run's last
        // character, whose own lookahead succeeds because it is an acronym
        // character. A one-character run has nothing to backtrack to.
        let matched_end = if run_end == characters.len() {
            run_end
        } else if run_end - run_start > 1 {
            run_end - 1
        } else {
            run_start
        };
        if matched_end > run_start {
            if let Some(run) = characters.get(run_start..matched_end) {
                output.push_str(&title_case(run));
            }
            index = matched_end;
        } else if let Some(run) = characters.get(run_start..run_end) {
            output.extend(run);
        }
    }
    output
}

/// Return whether one character belongs to the pinned `[A-Z\d]` class.
fn is_acronym_char(character: char) -> bool {
    character.is_ascii_uppercase() || character.is_ascii_digit()
}

/// Title-case one acronym run the way Python's `str.title` does.
///
/// A cased character that follows an uncased character becomes upper-case;
/// every other cased character becomes lower-case. A digit is uncased.
fn title_case(run: &[char]) -> String {
    let mut output = String::with_capacity(run.len());
    let mut previous_is_cased = false;
    for &character in run {
        if character.is_ascii_alphabetic() {
            if previous_is_cased {
                output.push(character.to_ascii_lowercase());
            } else {
                output.push(character.to_ascii_uppercase());
            }
            previous_is_cased = true;
        } else {
            output.push(character);
            previous_is_cased = false;
        }
    }
    output
}

/// Join the words of `_separate_words` with one underscore.
///
/// The pinned separator pattern is `[\-_]*[A-Z][^A-Z]*[\-_]*`. The trailing
/// separator run is always empty after the greedy `[^A-Z]*`, so a word is the
/// separators before one ASCII uppercase letter plus every following
/// non-uppercase character.
fn separate_words(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut pieces: Vec<String> = Vec::new();
    let mut cursor = 0;
    let mut search = 0;
    while search < characters.len() {
        let Some(end) = match_word(&characters, search) else {
            search += 1;
            continue;
        };
        if let Some(before) = characters.get(cursor..search) {
            push_non_empty(&mut pieces, before);
        }
        if let Some(word) = characters.get(search..end) {
            push_non_empty(&mut pieces, word);
        }
        cursor = end;
        search = end;
    }
    if let Some(tail) = characters.get(cursor..) {
        push_non_empty(&mut pieces, tail);
    }
    pieces.join("_")
}

/// Match one word of the pinned separator pattern at `start`.
fn match_word(characters: &[char], start: usize) -> Option<usize> {
    let mut index = start;
    while characters
        .get(index)
        .is_some_and(|&character| is_separator(character))
    {
        index += 1;
    }
    let character = *characters.get(index)?;
    if !character.is_ascii_uppercase() {
        return None;
    }
    index += 1;
    while characters
        .get(index)
        .is_some_and(|&character| !character.is_ascii_uppercase())
    {
        index += 1;
    }
    Some(index)
}

/// Return whether one character is a pinned word separator.
fn is_separator(character: char) -> bool {
    character == '-' || character == '_'
}

/// Append a non-empty piece to the split list.
fn push_non_empty(pieces: &mut Vec<String>, characters: &[char]) {
    if !characters.is_empty() {
        pieces.push(characters.iter().collect());
    }
}

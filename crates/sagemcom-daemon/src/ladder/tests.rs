// SPDX-License-Identifier: MIT

//! Unit tests for the pure ladder decision.
//!
//! Each test names one rule from `DESIGN.md` §10.2. The decision takes no
//! clock, performs no I/O and allocates nothing, so every case is a plain
//! value.

use super::{LadderInput, LadderOutcome, LinkStatus, WanOutcome, decide, outcome_from_status};

/// Build one input whose four steps are all up.
fn all_up() -> LadderInput {
    LadderInput {
        link: LinkStatus::Up,
        modem: true,
        wan: WanOutcome::Up,
        sites: true,
    }
}

/// Return every combination of the outcomes for one link status.
fn inputs_for_link(link: LinkStatus) -> impl Iterator<Item = LadderInput> {
    [true, false].into_iter().flat_map(move |modem| {
        [
            WanOutcome::Up,
            WanOutcome::Down,
            WanOutcome::Unknown,
            WanOutcome::TransportError,
        ]
        .into_iter()
        .flat_map(move |wan| {
            [true, false].into_iter().map(move |sites| LadderInput {
                link,
                modem,
                wan,
                sites,
            })
        })
    })
}

/// Return every combination of the four outcomes.
fn all_inputs() -> Vec<LadderInput> {
    [LinkStatus::Up, LinkStatus::Down]
        .into_iter()
        .flat_map(inputs_for_link)
        .collect()
}

#[test]
fn test_ladder_status_up_is_up() {
    // Arrange — the live fixture carries `UP`.
    let status = "up";

    // Act
    let outcome = outcome_from_status(status);

    // Assert
    assert_eq!(outcome, WanOutcome::Up);
}

#[test]
fn test_ladder_status_down_is_down() {
    // Arrange
    let status = "down";

    // Act
    let outcome = outcome_from_status(status);

    // Assert
    assert_eq!(outcome, WanOutcome::Down);
}

#[test]
fn test_ladder_status_unknown_is_unknown() {
    // Arrange — a value the design does not name must not fail the cycle.
    let status = "connecting";

    // Act
    let outcome = outcome_from_status(status);

    // Assert
    assert_eq!(outcome, WanOutcome::Unknown);
}

#[test]
fn test_ladder_status_case_insensitive() {
    // Arrange — the firmware may pad or upper-case the value.
    let statuses = (" UP ", "Down");

    // Act
    let outcomes = (
        outcome_from_status(statuses.0),
        outcome_from_status(statuses.1),
    );

    // Assert
    assert_eq!(outcomes, (WanOutcome::Up, WanOutcome::Down));
}

#[test]
fn test_ladder_link_down_skips() {
    // Arrange — every later step is up, but the link dominates.
    let ladder_input = LadderInput {
        link: LinkStatus::Down,
        ..all_up()
    };

    // Act
    let result = decide(ladder_input);

    // Assert — a skip is neither a success nor a failure (rule 1).
    assert_eq!(result, LadderOutcome::Skip);
}

#[test]
fn test_ladder_modem_down_short_circuit() {
    // Arrange — the WAN and site steps would both pass, so only the modem fails.
    let ladder_input = LadderInput {
        modem: false,
        ..all_up()
    };

    // Act
    let result = decide(ladder_input);

    // Assert — the modem failure short-circuits steps 3 and 4 (rule 3).
    assert_eq!(result, LadderOutcome::Failure);
}

#[test]
fn test_ladder_wan_down() {
    // Arrange — a healthy site list cannot rescue a down WAN.
    let ladder_input = LadderInput {
        wan: WanOutcome::Down,
        ..all_up()
    };

    // Act
    let result = decide(ladder_input);

    // Assert
    assert_eq!(result, LadderOutcome::Failure);
}

#[test]
fn test_ladder_wan_transport_error() {
    // Arrange — the WAN status call itself failed (rule 5).
    let ladder_input = LadderInput {
        wan: WanOutcome::TransportError,
        ..all_up()
    };

    // Act
    let result = decide(ladder_input);

    // Assert
    assert_eq!(result, LadderOutcome::Failure);
}

#[test]
fn test_ladder_wan_unknown_with_sites_ok_is_success() {
    // Arrange — an unknown WAN status does not count by itself (rule 4).
    let ladder_input = LadderInput {
        wan: WanOutcome::Unknown,
        ..all_up()
    };

    // Act
    let result = decide(ladder_input);

    // Assert
    assert_eq!(result, LadderOutcome::Success);
}

#[test]
fn test_ladder_wan_unknown_with_sites_failed_is_failure() {
    // Arrange — the site step still runs and decides the cycle (rule 4).
    let ladder_input = LadderInput {
        wan: WanOutcome::Unknown,
        sites: false,
        ..all_up()
    };

    // Act
    let result = decide(ladder_input);

    // Assert
    assert_eq!(result, LadderOutcome::Failure);
}

#[test]
fn test_ladder_sites_all_fail() {
    // Arrange — the WAN is up, and every site failed.
    let ladder_input = LadderInput {
        sites: false,
        ..all_up()
    };

    // Act
    let result = decide(ladder_input);

    // Assert
    assert_eq!(result, LadderOutcome::Failure);
}

#[test]
fn test_ladder_sites_one_success() {
    // Arrange — the site flag means at least one site answered below 400.
    let ladder_input = all_up();

    // Act
    let result = decide(ladder_input);

    // Assert
    assert_eq!(result, LadderOutcome::Success);
}

#[test]
fn test_ladder_success() {
    // Arrange — a success follows an earlier failure, and the decision keeps no state.
    let earlier_failure = LadderInput {
        sites: false,
        ..all_up()
    };

    // Act
    let outcomes = (decide(earlier_failure), decide(all_up()));

    // Assert — the success is independent of the earlier failure (rule 6).
    assert_eq!(outcomes, (LadderOutcome::Failure, LadderOutcome::Success));
}

#[test]
fn test_ladder_one_failure_per_cycle() {
    // Arrange
    let inputs = all_inputs();

    // Act
    let outcomes: Vec<LadderOutcome> = inputs.iter().map(|input| decide(*input)).collect();
    let skips = outcomes
        .iter()
        .filter(|outcome| **outcome == LadderOutcome::Skip)
        .count();
    let failures = outcomes
        .iter()
        .filter(|outcome| **outcome == LadderOutcome::Failure)
        .count();
    let successes = outcomes
        .iter()
        .filter(|outcome| **outcome == LadderOutcome::Success)
        .count();

    // Assert — one outcome per input: the 32 inputs split 16/14/2, so the
    // input where WAN and sites both fail counts one failure, not two (rule 2).
    assert_eq!((skips, failures, successes), (16, 14, 2));
}

#[test]
fn test_ladder_is_pure() {
    // Arrange — the function is a free function with no receiver or state.
    let function: fn(LadderInput) -> LadderOutcome = decide;
    let inputs = all_inputs();

    // Act
    let first: Vec<LadderOutcome> = inputs.iter().map(|input| function(*input)).collect();
    let second: Vec<LadderOutcome> = inputs.iter().map(|input| function(*input)).collect();

    // Assert — equal inputs give equal outputs on both calls.
    assert_eq!(first, second);
}

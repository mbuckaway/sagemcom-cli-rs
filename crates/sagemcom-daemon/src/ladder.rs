// SPDX-License-Identifier: MIT

//! Decide one ladder cycle from four probe outcomes.
//!
//! [`decide`] is pure: it reads no clock, performs no I/O and allocates
//! nothing. A local-link fault yields [`LadderOutcome::Skip`] and changes no
//! counter, so the decision alone can never act (`DESIGN.md` §10.2).

pub use crate::probes::LinkStatus;

/// Report the outcome of the WAN status call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WanOutcome {
    /// Report a WAN status of up.
    Up,
    /// Report a WAN status of down.
    Down,
    /// Report a WAN status of unknown.
    Unknown,
    /// Report a transport error from the WAN status call.
    TransportError,
}

/// Map one WAN status string to its ladder outcome.
///
/// The status is trimmed and compared ASCII-case-insensitively: `"up"` is
/// [`WanOutcome::Up`], `"down"` is [`WanOutcome::Down`], and every other
/// value, including an empty one, is [`WanOutcome::Unknown`]. The unknown
/// outcome does not count by itself; the site step still decides
/// (`DESIGN.md` §10.2).
#[must_use]
pub fn outcome_from_status(status: &str) -> WanOutcome {
    let status = status.trim();
    if status.eq_ignore_ascii_case("up") {
        WanOutcome::Up
    } else if status.eq_ignore_ascii_case("down") {
        WanOutcome::Down
    } else {
        WanOutcome::Unknown
    }
}

/// Hold the four outcomes that one cycle observes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LadderInput {
    /// Report the local-link status.
    pub link: LinkStatus,
    /// Report whether the modem answered on its TCP port.
    pub modem: bool,
    /// Report the WAN status outcome.
    pub wan: WanOutcome,
    /// Report whether at least one site answered with a status below 400.
    pub sites: bool,
}

/// Report the decision for one cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LadderOutcome {
    /// Skip the cycle and leave every counter unchanged.
    Skip,
    /// Record exactly one failure.
    Failure,
    /// Record one success.
    Success,
}

/// Decide one cycle from its four outcomes.
///
/// A down link skips the cycle. A failed modem check short-circuits the WAN
/// and site steps. A WAN status of down or a transport error fails the cycle.
/// An unknown WAN status leaves the decision to the sites. Every cycle yields
/// exactly one outcome, so a WAN and site fault cannot count twice
/// (`DESIGN.md` §10.2).
#[must_use]
pub fn decide(input: LadderInput) -> LadderOutcome {
    if input.link == LinkStatus::Down {
        return LadderOutcome::Skip;
    }
    if !input.modem {
        return LadderOutcome::Failure;
    }
    match input.wan {
        WanOutcome::Down | WanOutcome::TransportError => LadderOutcome::Failure,
        WanOutcome::Up | WanOutcome::Unknown => sites_decision(input.sites),
    }
}

/// Return the outcome that the site step decides.
fn sites_decision(sites: bool) -> LadderOutcome {
    if sites {
        LadderOutcome::Success
    } else {
        LadderOutcome::Failure
    }
}

#[cfg(test)]
mod tests;

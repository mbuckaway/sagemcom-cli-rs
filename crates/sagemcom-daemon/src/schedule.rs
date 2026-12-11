// SPDX-License-Identifier: MIT

//! Compute the next occurrence of a weekly reboot.
//!
//! [`WeeklySchedule::parse`] accepts a weekday that is case-insensitive, either
//! the three-letter form or the full English name. It accepts the time only in
//! the strict two-digit 24-hour form `HH:MM`, from `00:00` to `23:59`.
//!
//! [`WeeklySchedule::next_after`] is pure: it reads the instant and the time
//! zone that the caller supplies and performs no I/O. It resolves a daylight
//! saving gap the way `jiff` does, so `02:30` on a spring-forward day becomes
//! `03:30` at the daylight offset, and it takes the first occurrence of a
//! repeated hour on a fall-back day.

use std::time::SystemTime;

use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, Zoned};

/// Set the number of days in one week.
const DAYS_PER_WEEK: i64 = 7;

/// Hold one weekday and the local time of a weekly reboot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeeklySchedule {
    /// Set the weekday of the reboot.
    weekday: Weekday,
    /// Set the local time of day of the reboot.
    time: Time,
}

/// Report a weekday or time that [`WeeklySchedule::parse`] rejects.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScheduleError {
    /// Report a weekday that is not `mon..sun` or a full English name.
    #[error("must be mon..sun or a full English weekday name, not {value:?}")]
    Weekday {
        /// Set the rejected value.
        value: String,
    },
    /// Report a time that is not `HH:MM` in the 24-hour range.
    #[error("must be HH:MM in 00:00..=23:59, not {value:?}")]
    Time {
        /// Set the rejected value.
        value: String,
    },
}

impl WeeklySchedule {
    /// Parse one weekday and one time.
    ///
    /// The inputs are trimmed. The weekday comparison ignores case. The time
    /// must be exactly two digits, a colon, and two digits.
    ///
    /// # Errors
    ///
    /// Return [`ScheduleError::Weekday`] for a weekday that names no day, and
    /// [`ScheduleError::Time`] for a time outside `00:00..=23:59`.
    pub fn parse(weekday: &str, time_value: &str) -> Result<Self, ScheduleError> {
        let weekday = weekday.trim();
        let time_value = time_value.trim();
        Ok(Self {
            weekday: parse_weekday(weekday)?,
            time: parse_time(time_value)?,
        })
    }

    /// Return the next occurrence strictly after `after`.
    ///
    /// The function advances at most one week to the target weekday. When the
    /// result is not after the input, it adds one more week. An instant that
    /// `jiff` cannot represent, or a date whose advance overflows, returns
    /// `after` unchanged.
    #[must_use]
    pub fn next_after(&self, after: SystemTime, tz: &TimeZone) -> SystemTime {
        let Ok(timestamp) = Timestamp::try_from(after) else {
            return after;
        };
        let date = timestamp.to_zoned(tz.clone()).datetime().date();
        let ahead = self.weekday.since(date.weekday());
        let Ok(date) = date.checked_add(Span::new().days(i64::from(ahead))) else {
            return after;
        };
        let Some(candidate) = self.resolve(date, tz) else {
            return after;
        };
        if candidate.timestamp() > timestamp {
            return SystemTime::from(candidate.timestamp());
        }
        let Ok(date) = date.checked_add(Span::new().days(DAYS_PER_WEEK)) else {
            return after;
        };
        let Some(candidate) = self.resolve(date, tz) else {
            return after;
        };
        SystemTime::from(candidate.timestamp())
    }

    /// Resolve one civil date and the schedule time in one time zone.
    fn resolve(&self, date: Date, tz: &TimeZone) -> Option<Zoned> {
        let datetime = date.at(self.time.hour(), self.time.minute(), 0, 0);
        tz.to_zoned(datetime).ok()
    }
}

/// Return the weekday that one name selects.
fn parse_weekday(value: &str) -> Result<Weekday, ScheduleError> {
    let weekday = match value.to_ascii_lowercase().as_str() {
        "mon" | "monday" => Weekday::Monday,
        "tue" | "tuesday" => Weekday::Tuesday,
        "wed" | "wednesday" => Weekday::Wednesday,
        "thu" | "thursday" => Weekday::Thursday,
        "fri" | "friday" => Weekday::Friday,
        "sat" | "saturday" => Weekday::Saturday,
        "sun" | "sunday" => Weekday::Sunday,
        _ => {
            return Err(ScheduleError::Weekday {
                value: value.to_owned(),
            });
        }
    };
    Ok(weekday)
}

/// Return the time that one strict `HH:MM` value names.
fn parse_time(value: &str) -> Result<Time, ScheduleError> {
    let Some((hour, minute)) = value.split_once(':') else {
        return Err(time_error(value));
    };
    let Some(hour) = two_digit(hour) else {
        return Err(time_error(value));
    };
    let Some(minute) = two_digit(minute) else {
        return Err(time_error(value));
    };
    Time::new(hour, minute, 0, 0).map_err(|_| time_error(value))
}

/// Return the value of one two-digit ASCII field.
fn two_digit(value: &str) -> Option<i8> {
    if value.len() != 2 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(value.bytes().fold(0_i8, |total, byte| {
        total * 10 + i8::try_from(byte - b'0').unwrap_or(0)
    }))
}

/// Build the error of one rejected time.
fn time_error(value: &str) -> ScheduleError {
    ScheduleError::Time {
        value: value.to_owned(),
    }
}

#[cfg(test)]
mod tests;

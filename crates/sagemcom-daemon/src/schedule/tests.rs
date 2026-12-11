// SPDX-License-Identifier: MIT

//! Unit tests for the weekly schedule.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jiff::Timestamp;
use jiff::civil::{Weekday, date, time};
use jiff::tz::TimeZone;

use super::{ScheduleError, WeeklySchedule};

/// Return the UTC instant of one civil date and time.
#[expect(
    clippy::too_many_arguments,
    reason = "the test helper spells one civil instant"
)]
fn instant(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> SystemTime {
    let zoned = TimeZone::UTC
        .to_zoned(date(year, month, day).at(hour, minute, 0, 0))
        .expect("the UTC instant resolves");
    SystemTime::from(zoned.timestamp())
}

/// Return the eastern United States time zone from the tz database.
fn new_york() -> TimeZone {
    TimeZone::get("America/New_York").expect("the tz database holds America/New_York")
}

/// Build one weekly schedule from a test weekday and time.
fn schedule(weekday: &str, hour: i8, minute: i8) -> WeeklySchedule {
    let value = format!("{hour:02}:{minute:02}");
    WeeklySchedule::parse(weekday, &value).expect("the test weekday and time are valid")
}

#[test]
fn test_schedule_parse_abbreviation_is_case_insensitive() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("Sat", "03:00");

    // Assert
    assert_eq!(
        parsed,
        Ok(WeeklySchedule {
            weekday: Weekday::Saturday,
            time: time(3, 0, 0, 0),
        })
    );
}

#[test]
fn test_schedule_parse_full_name_is_case_insensitive() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("saturday", "03:00");

    // Assert
    assert_eq!(
        parsed,
        Ok(WeeklySchedule {
            weekday: Weekday::Saturday,
            time: time(3, 0, 0, 0),
        })
    );
}

#[test]
fn test_schedule_parse_uppercase_abbreviation_is_case_insensitive() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("SAT", "03:00");

    // Assert
    assert_eq!(
        parsed,
        Ok(WeeklySchedule {
            weekday: Weekday::Saturday,
            time: time(3, 0, 0, 0),
        })
    );
}

#[test]
fn test_schedule_parse_trims_outer_whitespace() {
    // Arrange and act
    let parsed = WeeklySchedule::parse(" Sat ", " 03:00 ");

    // Assert
    assert_eq!(
        parsed,
        Ok(WeeklySchedule {
            weekday: Weekday::Saturday,
            time: time(3, 0, 0, 0),
        })
    );
}

#[test]
fn test_schedule_parse_rejects_unknown_weekday() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("someday", "03:00");

    // Assert
    assert_eq!(
        parsed,
        Err(ScheduleError::Weekday {
            value: "someday".to_owned(),
        })
    );
}

#[test]
fn test_schedule_parse_rejects_empty_weekday() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("", "03:00");

    // Assert
    assert_eq!(
        parsed,
        Err(ScheduleError::Weekday {
            value: String::new(),
        })
    );
}

#[test]
fn test_schedule_parse_accepts_zero_padded_hour() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("mon", "03:00");

    // Assert
    assert_eq!(
        parsed,
        Ok(WeeklySchedule {
            weekday: Weekday::Monday,
            time: time(3, 0, 0, 0),
        })
    );
}

#[test]
fn test_schedule_parse_rejects_single_digit_hour() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("mon", "3:00");

    // Assert
    assert_eq!(
        parsed,
        Err(ScheduleError::Time {
            value: "3:00".to_owned(),
        })
    );
}

#[test]
fn test_schedule_parse_rejects_missing_colon() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("mon", "0300");

    // Assert
    assert_eq!(
        parsed,
        Err(ScheduleError::Time {
            value: "0300".to_owned(),
        })
    );
}

#[test]
fn test_schedule_parse_rejects_short_minute() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("mon", "03:0");

    // Assert
    assert_eq!(
        parsed,
        Err(ScheduleError::Time {
            value: "03:0".to_owned(),
        })
    );
}

#[test]
fn test_schedule_parse_rejects_hour_24() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("mon", "24:00");

    // Assert
    assert_eq!(
        parsed,
        Err(ScheduleError::Time {
            value: "24:00".to_owned(),
        })
    );
}

#[test]
fn test_schedule_parse_rejects_minute_60() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("mon", "03:60");

    // Assert
    assert_eq!(
        parsed,
        Err(ScheduleError::Time {
            value: "03:60".to_owned(),
        })
    );
}

#[test]
fn test_schedule_parse_rejects_empty_time() {
    // Arrange and act
    let parsed = WeeklySchedule::parse("mon", "");

    // Assert
    assert_eq!(
        parsed,
        Err(ScheduleError::Time {
            value: String::new(),
        })
    );
}

#[test]
fn test_schedule_next_after_wednesday_same_day_future_returns_today() {
    // Arrange — Wednesday 12:00 UTC and a Wednesday 18:00 target.
    let schedule = schedule("wed", 18, 0);
    let tz = TimeZone::UTC;
    let after = instant(2024, 3, 6, 12, 0);

    // Act
    let next = schedule.next_after(after, &tz);

    // Assert
    assert_eq!(next, instant(2024, 3, 6, 18, 0));
}

#[test]
fn test_schedule_next_after_wednesday_same_day_past_returns_next_week() {
    // Arrange — Wednesday 12:00 UTC and a Wednesday 08:00 target.
    let schedule = schedule("wed", 8, 0);
    let tz = TimeZone::UTC;
    let after = instant(2024, 3, 6, 12, 0);

    // Act
    let next = schedule.next_after(after, &tz);

    // Assert
    assert_eq!(next, instant(2024, 3, 13, 8, 0));
}

#[test]
fn test_schedule_next_after_monday_returns_next_monday() {
    // Arrange — Wednesday 2024-03-06 12:00 UTC and a Monday target.
    let schedule = schedule("mon", 8, 0);
    let tz = TimeZone::UTC;
    let after = instant(2024, 3, 6, 12, 0);

    // Act
    let next = schedule.next_after(after, &tz);

    // Assert
    assert_eq!(next, instant(2024, 3, 11, 8, 0));
}

#[test]
fn test_schedule_next_after_tuesday_returns_next_tuesday() {
    // Arrange — Wednesday 2024-03-06 12:00 UTC and a Tuesday target.
    let schedule = schedule("tue", 8, 0);
    let tz = TimeZone::UTC;
    let after = instant(2024, 3, 6, 12, 0);

    // Act
    let next = schedule.next_after(after, &tz);

    // Assert
    assert_eq!(next, instant(2024, 3, 12, 8, 0));
}

#[test]
fn test_schedule_next_after_thursday_returns_next_thursday() {
    // Arrange — Wednesday 2024-03-06 12:00 UTC and a Thursday target.
    let schedule = schedule("thu", 8, 0);
    let tz = TimeZone::UTC;
    let after = instant(2024, 3, 6, 12, 0);

    // Act
    let next = schedule.next_after(after, &tz);

    // Assert
    assert_eq!(next, instant(2024, 3, 7, 8, 0));
}

#[test]
fn test_schedule_next_after_friday_returns_next_friday() {
    // Arrange — Wednesday 2024-03-06 12:00 UTC and a Friday target.
    let schedule = schedule("fri", 8, 0);
    let tz = TimeZone::UTC;
    let after = instant(2024, 3, 6, 12, 0);

    // Act
    let next = schedule.next_after(after, &tz);

    // Assert
    assert_eq!(next, instant(2024, 3, 8, 8, 0));
}

#[test]
fn test_schedule_next_after_saturday_returns_next_saturday() {
    // Arrange — Wednesday 2024-03-06 12:00 UTC and a Saturday target.
    let schedule = schedule("sat", 8, 0);
    let tz = TimeZone::UTC;
    let after = instant(2024, 3, 6, 12, 0);

    // Act
    let next = schedule.next_after(after, &tz);

    // Assert
    assert_eq!(next, instant(2024, 3, 9, 8, 0));
}

#[test]
fn test_schedule_next_after_sunday_returns_next_sunday() {
    // Arrange — Wednesday 2024-03-06 12:00 UTC and a Sunday target.
    let schedule = schedule("sun", 8, 0);
    let tz = TimeZone::UTC;
    let after = instant(2024, 3, 6, 12, 0);

    // Act
    let next = schedule.next_after(after, &tz);

    // Assert
    assert_eq!(next, instant(2024, 3, 10, 8, 0));
}

#[test]
fn test_schedule_next_after_spring_forward_gap_shifts_forward() {
    // Arrange — 2024-03-10 02:30 America/New_York is inside the DST gap.
    let schedule = schedule("sun", 2, 30);
    let tz = new_york();
    let after = instant(2024, 3, 10, 5, 0);

    // Act — the gap resolves to 03:30-04:00, that is 07:30 UTC.
    let next = schedule.next_after(after, &tz);

    // Assert
    assert_eq!(next, instant(2024, 3, 10, 7, 30));
}

#[test]
fn test_schedule_next_after_fall_back_fold_uses_first_offset() {
    // Arrange — 2024-11-03 01:30 America/New_York repeats once.
    let schedule = schedule("sun", 1, 30);
    let tz = new_york();
    let after = instant(2024, 11, 3, 5, 0);

    // Act — the fold resolves to the first occurrence, that is 05:30 UTC.
    let next = schedule.next_after(after, &tz);

    // Assert
    assert_eq!(next, instant(2024, 11, 3, 5, 30));
}

#[test]
fn test_schedule_next_after_uses_the_local_weekday_across_utc_midnight() {
    // Arrange — Wednesday 22:00 in New York is already Thursday 03:00 UTC.
    let schedule = schedule("wed", 23, 30);
    let tz = new_york();
    let after = instant(2024, 1, 11, 3, 0);

    // Act — the target is Wednesday 23:30 local, Thursday 04:30 UTC.
    let next = schedule.next_after(after, &tz);

    // Assert — the local Wednesday is chosen, not the UTC Thursday.
    assert_eq!(next, instant(2024, 1, 11, 4, 30));
}

#[test]
fn test_schedule_next_after_inclusive_time_bounds() {
    // Arrange — Wednesday 22:00 in New York and both inclusive bounds.
    let tz = new_york();
    let after = instant(2024, 1, 11, 3, 0);

    // Act
    let midnight = schedule("wed", 0, 0).next_after(after, &tz);
    let last_minute = schedule("wed", 23, 59).next_after(after, &tz);

    // Assert — 00:00 already passed on the local Wednesday, so it waits for
    // next week; 23:59 is still ahead today.
    assert_eq!(midnight, instant(2024, 1, 17, 5, 0));
    assert_eq!(last_minute, instant(2024, 1, 11, 4, 59));
}

#[test]
fn test_schedule_next_after_out_of_range_instant_returns_after() {
    // Arrange — an instant that jiff cannot represent.
    let schedule = schedule("sat", 8, 0);
    let after = UNIX_EPOCH
        .checked_sub(Duration::from_secs(1_000_000_000_000))
        .expect("the test instant fits SystemTime");

    // Act
    let next = schedule.next_after(after, &TimeZone::UTC);

    // Assert — an unrepresentable input is returned unchanged.
    assert_eq!(next, after);
}

#[test]
fn test_schedule_next_after_last_representable_day_returns_after() {
    // Arrange — the last instant that jiff represents, with no room for a week.
    let schedule = schedule("sat", 8, 0);
    let after = SystemTime::from(Timestamp::MAX);

    // Act
    let next = schedule.next_after(after, &TimeZone::UTC);

    // Assert — a date that cannot advance is returned unchanged.
    assert_eq!(next, after);
}

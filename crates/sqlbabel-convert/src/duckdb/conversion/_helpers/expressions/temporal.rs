//! Dates, times and timestamps written as text: read when the query converts as DuckDB reads them and written as BigQuery literals, raising where DuckDB's value lies outside BigQuery's range.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::constants::{
    INFINITY_TEXT, MAX_FRACTION_DIGITS, MAX_YEAR, MICROS_PER_DAY, TEMPORAL_RANGE_DIVERGENCE,
    TEMPORAL_RANGE_ERROR,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// How DuckDB reads a temporal text: a value BigQuery writes as this literal, a value outside BigQuery's range, or text no rule here reads.
enum Reading {
    Literal(String),
    Outside,
    Unread,
}

/// A time of day: hours, minutes, seconds and the digits after the point as written.
struct Clock {
    hours: u32,
    minutes: u32,
    seconds: u32,
    fraction: String,
}

impl Clock {
    /// The time as `HH:MM:SS[.f]`.
    fn text(&self) -> String {
        let fraction = match self.fraction.is_empty() {
            true => String::new(),
            false => format!(".{}", self.fraction),
        };
        format!(
            "{:02}:{:02}:{:02}{fraction}",
            self.hours, self.minutes, self.seconds
        )
    }

    /// Microseconds since midnight.
    fn micros(&self) -> i64 {
        let fraction: i64 = format!("{:0<6}", self.fraction).parse().unwrap_or(0);
        (i64::from(self.hours) * 3600 + i64::from(self.minutes) * 60 + i64::from(self.seconds))
            * 1_000_000
            + fraction
    }
}

/// The literal text `text` cast to the temporal `target`, as DuckDB reads it: a BigQuery literal, the range guard's raise where BigQuery holds no such value, or a refusal for text no rule reads.
pub(crate) fn temporal_text(
    text: &str,
    target: DuckdbType,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let reading = match target {
        DuckdbType::Date => date_reading(text),
        DuckdbType::Timestamp => timestamp_reading(text, false),
        DuckdbType::TimestampTz => timestamp_reading(text, true),
        DuckdbType::Time => time_reading(text),
        _ => Reading::Unread,
    };
    match reading {
        Reading::Literal(sql) => Ok(constant(Constant::Temporal(sql), target)),
        Reading::Outside => {
            site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, "cast");
            Ok(constant(
                Constant::Temporal(format!("ERROR({})", string_literal(TEMPORAL_RANGE_ERROR))),
                target,
            ))
        }
        Reading::Unread => Err(outside(
            "cast",
            format!(
                "no rule reads `{text}` as a {} as DuckDB does",
                target.name()
            ),
        )),
    }
}

/// DuckDB's reading of `text` as a DATE.
fn date_reading(text: &str) -> Reading {
    if infinite(text) {
        return Reading::Outside;
    }
    match calendar_date(text) {
        Some((year, ..)) if !(1..=MAX_YEAR).contains(&year) => Reading::Outside,
        Some((year, month, day)) => {
            Reading::Literal(format!("DATE '{year:04}-{month:02}-{day:02}'"))
        }
        None => Reading::Unread,
    }
}

/// DuckDB's reading of `text` as a TIMESTAMP, or as a TIMESTAMPTZ in UTC when `zoned`.
fn timestamp_reading(text: &str, zoned: bool) -> Reading {
    if infinite(text) {
        return Reading::Outside;
    }
    let (date, rest) = match text.split_once([' ', 'T']) {
        Some((date, rest)) => (date, rest),
        None => (text, "00:00:00"),
    };
    let (clock, offset) = match zoned {
        true => match split_offset(rest) {
            Some((clock, offset)) => (clock, offset),
            None => return Reading::Unread,
        },
        false => (rest, 0),
    };
    let (Some((year, month, day)), Some(clock)) = (calendar_date(date), clock_time(clock)) else {
        return Reading::Unread;
    };
    if clock.hours == 24 {
        return Reading::Unread;
    }
    let local = i64::from(days_from_civil(year, month, day)) * MICROS_PER_DAY + clock.micros();
    let instant = local - i64::from(offset) * 60_000_000;
    let lowest = i64::from(days_from_civil(1, 1, 1)) * MICROS_PER_DAY;
    let highest = i64::from(days_from_civil(MAX_YEAR, 12, 31) + 1) * MICROS_PER_DAY;
    let within = match zoned {
        true => (lowest..highest).contains(&instant),
        false => (1..=MAX_YEAR).contains(&year),
    };
    if !within {
        return Reading::Outside;
    }
    let written = format!("{year:04}-{month:02}-{day:02} {}", clock.text());
    Reading::Literal(match zoned {
        true => format!(
            "TIMESTAMP '{written}{}'",
            offset_text(offset)
        ),
        false => format!("DATETIME '{written}'"),
    })
}

/// DuckDB's reading of `text` as a TIME.
fn time_reading(text: &str) -> Reading {
    match clock_time(text) {
        Some(clock) if clock.hours == 24 => Reading::Outside,
        Some(clock) => Reading::Literal(format!("TIME '{}'", clock.text())),
        None => Reading::Unread,
    }
}

/// Whether `text` is DuckDB's infinity or minus infinity, in any case.
fn infinite(text: &str) -> bool {
    text.strip_prefix('-')
        .unwrap_or(text)
        .eq_ignore_ascii_case(INFINITY_TEXT)
}

/// The year, month and day of `YYYY-M-D`, with one or two digits for the month and day; `None` for any other text or a day the month lacks.
fn calendar_date(text: &str) -> Option<(i32, u32, u32)> {
    let mut parts = text.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some()
        || year.len() != 4
        || !(1..=2).contains(&month.len())
        || !(1..=2).contains(&day.len())
        || !(year.bytes().chain(month.bytes()).chain(day.bytes())).all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let (year, month, day): (i32, u32, u32) = (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    ((1..=12).contains(&month) && (1..=days_in_month(year, month)).contains(&day))
        .then_some((year, month, day))
}

/// `HH:MM:SS` with up to six digits after the point; hours run to 24, which only `24:00:00` may hold.
fn clock_time(text: &str) -> Option<Clock> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let mut parts = whole.split(':');
    let (hours, minutes, seconds) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = |part: &str| part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit());
    if parts.next().is_some()
        || !(digits(hours) && digits(minutes) && digits(seconds))
        || fraction.len() > MAX_FRACTION_DIGITS
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || (text.contains('.') && fraction.is_empty())
    {
        return None;
    }
    let clock = Clock {
        hours: hours.parse().ok()?,
        minutes: minutes.parse().ok()?,
        seconds: seconds.parse().ok()?,
        fraction: fraction.to_owned(),
    };
    let midnight_after = clock.hours == 24 && clock.micros() == 24 * 3_600_000_000;
    (clock.minutes < 60 && clock.seconds < 60 && (clock.hours < 24 || midnight_after))
        .then_some(clock)
}

/// The clock text of `text` and the minutes its `+HH`, `+HH:MM` or `+HHMM` offset adds, none meaning UTC.
fn split_offset(text: &str) -> Option<(&str, i32)> {
    let Some(at) = text.rfind(['+', '-']) else {
        return Some((text, 0));
    };
    let (clock, offset) = text.split_at(at);
    let sign = if offset.starts_with('-') { -1 } else { 1 };
    let digits: String = offset[1..].chars().filter(|character| *character != ':').collect();
    if !matches!(digits.len(), 2 | 4) || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = digits[..2].parse().ok()?;
    let minutes: i32 = digits.get(2..).map_or(Some(0), |part| part.parse().ok())?;
    (hours < 16 && minutes < 60).then_some((clock, sign * (hours * 60 + minutes)))
}

/// An offset of `minutes` as `+HH:MM`.
fn offset_text(minutes: i32) -> String {
    let sign = if minutes < 0 { '-' } else { '+' };
    let minutes = minutes.abs();
    format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The days in `month` of `year` in the proleptic Gregorian calendar.
fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(year: i32, month: u32, day: u32) -> i32 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i32::try_from(month).unwrap_or(1);
    let day = i32::try_from(day).unwrap_or(1);
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

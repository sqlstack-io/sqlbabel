//! Dates, times and timestamps written as text: read when the query converts as DuckDB reads them and written as BigQuery literals, raising where DuckDB's value lies outside BigQuery's range.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{outside, refused};
use crate::duckdb::conversion::constants::{
    CLOCK_FIELD_DIGITS, FEBRUARY, HOURS_PER_DAY, INFINITY_TEXT, MAX_FRACTION_DIGITS, MAX_YEAR,
    MICROS_PER_DAY, MICROS_PER_HOUR, MICROS_PER_MINUTE, MICROS_PER_SECOND, MINUTES_PER_HOUR,
    NANOSECOND_DIGITS, NANOSECOND_ERROR, NANOSECOND_YEARS, OFFSET_HOURS_LIMIT, SECONDS_PER_MINUTE,
    SESSION_ZONE_DIVERGENCE, TEMPORAL_RANGE_DIVERGENCE, TEMPORAL_RANGE_ERROR,
    TEXT_RAISE_DIVERGENCE, TRY_NANOSECOND_REFUSAL, TRY_RANGE_REFUSAL, TRY_TEXT_REFUSAL,
    YEAR_DIGITS,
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
    hours: i64,
    minutes: i64,
    seconds: i64,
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
        let fraction: i64 = digit_value(&format!("{:0<6}", self.fraction)).unwrap_or(0);
        self.hours * MICROS_PER_HOUR
            + self.minutes * MICROS_PER_MINUTE
            + self.seconds * MICROS_PER_SECOND
            + fraction
    }
}

/// The literal text `text` cast to the temporal `target`, as DuckDB reads it: a BigQuery literal, the range guard's raise where BigQuery holds no such value, or a refusal for text no rule reads.
pub(crate) fn temporal_text(
    text: &str,
    target: DuckdbType,
    try_cast: bool,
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
        Reading::Literal(sql) => {
            let offset = text
                .split_once([' ', 'T'])
                .is_some_and(|(_, clock)| clock.contains(['+', '-']));
            if target == DuckdbType::TimestampTz && !offset {
                site.log.divergence(SESSION_ZONE_DIVERGENCE, "cast");
            }
            Ok(constant(Constant::Temporal(sql), target))
        }
        Reading::Outside if try_cast => Err(refused("try_cast", TRY_RANGE_REFUSAL.to_owned())),
        Reading::Outside => {
            site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, "cast");
            Ok(constant(
                Constant::Temporal(range_error(target, TEMPORAL_RANGE_ERROR)),
                target,
            ))
        }
        Reading::Unread => Err(refused(
            "cast",
            format!(
                "no rule reads `{text}` as a {} as DuckDB does",
                target.name()
            ),
        )),
    }
}

/// The range guard's raise of `message` as a value of `target`; BigQuery casts an ERROR to a DATE or a TIMESTAMP, and reaches a DATETIME or a TIME only through a TIMESTAMP.
pub(crate) fn range_error(target: DuckdbType, message: &str) -> String {
    let raised = format!("ERROR({})", string_literal(message));
    match target {
        DuckdbType::Date => format!("CAST({raised} AS DATE)"),
        DuckdbType::Timestamp => format!("DATETIME(CAST({raised} AS TIMESTAMP))"),
        DuckdbType::Time => format!("TIME(CAST({raised} AS TIMESTAMP))"),
        _ => format!("CAST({raised} AS TIMESTAMP)"),
    }
}

/// DuckDB's timestamp and time types of another precision: the type they hold in BigQuery and the digits after the point they keep.
pub(crate) fn unit_type(to: &Value) -> Option<(DuckdbType, usize)> {
    let name = to.get("name").and_then(Value::as_str)?;
    match name.to_ascii_uppercase().as_str() {
        "TIMESTAMP_NS" => Some((DuckdbType::Timestamp, NANOSECOND_DIGITS)),
        "TIMESTAMPTZ_NS" => Some((DuckdbType::TimestampTz, NANOSECOND_DIGITS)),
        "TIME_NS" => Some((DuckdbType::Time, NANOSECOND_DIGITS)),
        "TIMESTAMP_MS" => Some((DuckdbType::Timestamp, 3)),
        "TIMESTAMP_S" => Some((DuckdbType::Timestamp, 0)),
        _ => None,
    }
}

/// A microsecond timestamp fits DuckDB's signed nanosecond count only inside these inclusive bounds.
fn nanosecond_timestamp(sql: &str, target: DuckdbType) -> Emitted {
    let kind = target.bigquery_name();
    let error = range_error(target, "Timestamp outside the nanosecond range");
    computed(
        format!(
            "WITH(ns_value AS {sql}, IF(ns_value NOT BETWEEN {kind} '1677-09-21 00:12:43.145225' AND {kind} '2262-04-11 23:47:16.854775', {error}, ns_value))"
        ),
        target,
        true,
    )
}

/// A numeric offset needs two hour digits in DuckDB. BigQuery also needs the colon before minutes.
pub(crate) fn zoned_timestamp(sql: &str, nanoseconds: bool, site: Site<'_>) -> Emitted {
    site.log.divergence(TEXT_RAISE_DIVERGENCE, "cast");
    let (first, last) = NANOSECOND_YEARS;
    let range = if nanoseconds {
        format!(" AND LEFT(t, 4) BETWEEN '{first}' AND '{last}'")
    } else {
        String::new()
    };
    computed(
        format!(
            r"WITH(t AS {sql}, IF(t IS NULL, NULL,
        IF(REGEXP_CONTAINS(t, r'^[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}}[ T]([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\.[0-9]{{1,6}})?[+-](0[0-9]|1[0-4])(:?[0-5][0-9])?$'){range},
        CAST(REGEXP_REPLACE(t, r'([+-][0-9]{{2}})([0-9]{{2}})$', r'\1:\2') AS TIMESTAMP),
        ERROR('Expected a timestamp with a numeric offset'))))"
        ),
        DuckdbType::TimestampTz,
        true,
    )
}

/// DuckDB first truncates to microseconds, then rounds ties away from the Unix epoch.
fn rounded_timestamp(sql: &str, digits: usize, site: Site<'_>) -> Emitted {
    site.log.divergence(TEXT_RAISE_DIVERGENCE, "cast");
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, "cast");
    let unit = MICROS_PER_SECOND / 10_i64.pow(digits as u32);
    let half = unit / 2;
    computed(
        format!(
            r"WITH(t AS {sql}, us AS UNIX_MICROS(CAST(REGEXP_REPLACE(t, r'(\.[0-9]{{6}})[0-9]+$', r'\1') AS TIMESTAMP)),
        DATETIME(IF(t IS NULL, NULL, IF(REGEXP_CONTAINS(t, r'^[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}}[ T]([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\.[0-9]+)?$'),
        TIMESTAMP_MICROS(DIV(us + SIGN(us) * {half}, {unit}) * {unit}),
        ERROR('Expected a timestamp without a time zone'))), 'UTC'))"
        ),
        DuckdbType::Timestamp,
        true,
    )
}

/// `value` cast to a timestamp or time keeping `digits` after the point.
pub(crate) fn unit_cast(
    value: Emitted,
    (target, digits): (DuckdbType, usize),
    try_cast: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let unrounded = |source: DuckdbType| {
        outside(
            "cast",
            format!(
                "no rule rounds a {} to {digits} digits after the point as DuckDB does",
                source.name()
            ),
        )
    };
    let nanoseconds = digits == NANOSECOND_DIGITS;
    let ranged = try_cast && nanoseconds && target != DuckdbType::Time;
    let out_of_range = || refused("try_cast", TRY_NANOSECOND_REFUSAL.to_owned());
    match (&value.constant, value.data_type) {
        (Some(Constant::Null), _) => Ok(constant(Constant::Null, target)),
        (Some(Constant::Text(text)), DuckdbType::Varchar) if ranged && !nanosecond_year(text) => {
            Err(out_of_range())
        }
        (Some(Constant::Text(text)), DuckdbType::Varchar) => {
            let (kept, dropped) = split_fraction(text, MAX_FRACTION_DIGITS.min(digits));
            if dropped.bytes().all(|byte| byte == b'0') {
                let literal = temporal_text(&kept, target, try_cast, site)?;
                if nanoseconds && target != DuckdbType::Time && !nanosecond_year(text) {
                    return Ok(nanosecond_timestamp(&literal.sql, target));
                }
                return Ok(literal);
            }
            if !nanoseconds && !try_cast {
                return Ok(rounded_timestamp(&value.sql, digits, site));
            }
            if try_cast {
                return Err(unrounded(DuckdbType::Varchar));
            }
            site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, "cast");
            Ok(constant(
                Constant::Temporal(range_error(target, NANOSECOND_ERROR)),
                target,
            ))
        }
        (_, DuckdbType::Varchar) if try_cast => {
            Err(refused("try_cast", TRY_TEXT_REFUSAL.to_owned()))
        }
        (_, DuckdbType::Varchar) if nanoseconds && target != DuckdbType::TimestampTz => {
            site.log.divergence(TEXT_RAISE_DIVERGENCE, &target.name());
            let sql = format!("CAST({} AS {})", value.sql, target.bigquery_name());
            Ok(if target == DuckdbType::Time {
                computed(sql, target, true)
            } else {
                nanosecond_timestamp(&sql, target)
            })
        }
        (_, DuckdbType::Varchar) if nanoseconds => Ok(zoned_timestamp(&value.sql, true, site)),
        (_, DuckdbType::Varchar) => Ok(rounded_timestamp(&value.sql, digits, site)),
        (_, source) if source == target && ranged => Err(out_of_range()),
        (_, source) if source == target && nanoseconds && target != DuckdbType::Time => {
            Ok(nanosecond_timestamp(&value.sql, target))
        }
        (_, source) if source == target && nanoseconds => Ok(value),
        (_, source) => Err(unrounded(source)),
    }
}

/// Whether `text` starts with a year every instant of which DuckDB's nanosecond timestamps hold.
fn nanosecond_year(text: &str) -> bool {
    let (first, last) = NANOSECOND_YEARS;
    let Some(digits) = text
        .trim_ascii()
        .get(..YEAR_DIGITS + 1)
        .and_then(|year| year.strip_suffix('-'))
    else {
        return false;
    };
    let mut year: u16 = 0;
    for digit in digits.bytes() {
        if !digit.is_ascii_digit() {
            return false;
        }
        year = year * 10 + u16::from(digit - b'0');
    }
    (first..=last).contains(&year)
}

/// `text` with the digits after its point cut to `keep`, and the digits cut.
fn split_fraction(text: &str, keep: usize) -> (String, String) {
    let Some(point) = text.find('.') else {
        return (text.to_owned(), String::new());
    };
    let run = text[point + 1..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    let end = point + 1 + run;
    let cut = point + 1 + keep.min(run);
    let head = match keep {
        0 => &text[..point],
        _ => &text[..cut],
    };
    (format!("{head}{}", &text[end..]), text[cut..end].to_owned())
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
    if clock.hours == HOURS_PER_DAY {
        return Reading::Unread;
    }
    let local = i64::from(days_from_civil(year, month, day)) * MICROS_PER_DAY + clock.micros();
    let instant = local - offset * MICROS_PER_MINUTE;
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
        true => format!("TIMESTAMP '{written}{}'", offset_text(offset)),
        false => format!("DATETIME '{written}'"),
    })
}

/// DuckDB's reading of `text` as a TIME.
fn time_reading(text: &str) -> Reading {
    match clock_time(text) {
        Some(clock) if clock.hours == HOURS_PER_DAY => Reading::Outside,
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
pub(crate) fn calendar_date(text: &str) -> Option<(i32, u32, u32)> {
    let mut parts = text.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some()
        || year.len() != YEAR_DIGITS
        || !(1..=2).contains(&month.len())
        || !(1..=2).contains(&day.len())
        || !(year.bytes().chain(month.bytes()).chain(day.bytes())).all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let (year, month, day): (i32, u32, u32) =
        (digit_value(year)?, digit_value(month)?, digit_value(day)?);
    ((1..=12).contains(&month) && (1..=days_in_month(year, month)).contains(&day))
        .then_some((year, month, day))
}

/// Elapsed microseconds since midnight, including DuckDB's distinct end of day.
pub(crate) fn time_micros(text: &str) -> Option<i64> {
    clock_time(text).map(|clock| clock.micros())
}

/// `HH:MM:SS` with up to six digits after the point; hours run to 24, which only `24:00:00` may hold.
fn clock_time(text: &str) -> Option<Clock> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let mut parts = whole.split(':');
    let (hours, minutes, seconds) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = |part: &str| {
        part.len() == CLOCK_FIELD_DIGITS && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    if parts.next().is_some()
        || !(digits(hours) && digits(minutes) && digits(seconds))
        || fraction.len() > MAX_FRACTION_DIGITS
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || (text.contains('.') && fraction.is_empty())
    {
        return None;
    }
    let clock = Clock {
        hours: digit_value(hours)?,
        minutes: digit_value(minutes)?,
        seconds: digit_value(seconds)?,
        fraction: fraction.to_owned(),
    };
    let midnight_after = clock.hours == HOURS_PER_DAY && clock.micros() == MICROS_PER_DAY;
    (clock.minutes < MINUTES_PER_HOUR
        && clock.seconds < SECONDS_PER_MINUTE
        && (clock.hours < HOURS_PER_DAY || midnight_after))
        .then_some(clock)
}

/// The clock text of `text` and the minutes its `+HH`, `+HH:MM` or `+HHMM` offset adds, none meaning UTC.
pub(crate) fn split_offset(text: &str) -> Option<(&str, i64)> {
    let Some(at) = text.rfind(['+', '-']) else {
        return Some((text, 0));
    };
    let (clock, offset) = text.split_at(at);
    let sign = if offset.starts_with('-') { -1 } else { 1 };
    let digits: String = offset[1..]
        .chars()
        .filter(|character| *character != ':')
        .collect();
    if !matches!(digits.len(), 2 | 4) || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (hours, minutes) = digits.split_at(CLOCK_FIELD_DIGITS);
    let hours: i64 = digit_value(hours)?;
    let minutes: i64 = match minutes {
        "" => 0,
        minutes => digit_value(minutes)?,
    };
    (hours < OFFSET_HOURS_LIMIT && minutes < MINUTES_PER_HOUR)
        .then_some((clock, sign * (hours * MINUTES_PER_HOUR + minutes)))
}

/// An offset of `minutes` as `+HH:MM`.
fn offset_text(minutes: i64) -> String {
    let sign = if minutes < 0 { '-' } else { '+' };
    let minutes = minutes.abs();
    format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The value of `text`, a run of ASCII digits, as `T`; `None` for empty text, another character or a value `T` cannot hold.
pub(crate) fn digit_value<T: TryFrom<i128>>(text: &str) -> Option<T> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = text.bytes().try_fold(0i128, |value, byte| {
        value.checked_mul(10)?.checked_add(i128::from(byte - b'0'))
    })?;
    let Ok(value) = T::try_from(value) else {
        return None;
    };
    Some(value)
}

/// The days in `month` of `year` in the proleptic Gregorian calendar.
pub(crate) fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The instant a TIMESTAMPTZ text with its own offset names, in microseconds since 1970-01-01 UTC, where BigQuery holds it; `None` for other text, as text whose instant the session's zone decides.
pub(crate) fn zoned_instant(text: &str) -> Option<i64> {
    let (date, rest) = text.split_once([' ', 'T'])?;
    if !rest.contains(['+', '-']) || !matches!(timestamp_reading(text, true), Reading::Literal(_)) {
        return None;
    }
    let (clock, offset) = split_offset(rest)?;
    let (year, month, day) = calendar_date(date)?;
    let clock = clock_time(clock)?;
    Some(
        i64::from(days_from_civil(year, month, day)) * MICROS_PER_DAY + clock.micros()
            - offset * MICROS_PER_MINUTE,
    )
}

/// The microseconds since 1970-01-01 a TIMESTAMP text names, as DuckDB counts them without a zone, where BigQuery holds it; `None` for other text.
pub(crate) fn naive_instant(text: &str) -> Option<i64> {
    if !matches!(timestamp_reading(text, false), Reading::Literal(_)) {
        return None;
    }
    let (date, clock) = text.split_once([' ', 'T']).unwrap_or((text, "00:00:00"));
    let (year, month, day) = calendar_date(date)?;
    let clock = clock_time(clock)?;
    Some(i64::from(days_from_civil(year, month, day)) * MICROS_PER_DAY + clock.micros())
}

/// The BigQuery literal of the instant `micros` microseconds after 1970-01-01 UTC.
pub(crate) fn instant_literal(micros: i64) -> String {
    let of_day = micros.rem_euclid(MICROS_PER_DAY);
    let (year, month, day) = civil_from_days(micros.div_euclid(MICROS_PER_DAY));
    let clock = Clock {
        hours: of_day / MICROS_PER_HOUR,
        minutes: of_day % MICROS_PER_HOUR / MICROS_PER_MINUTE,
        seconds: of_day % MICROS_PER_MINUTE / MICROS_PER_SECOND,
        fraction: format!("{:06}", of_day % MICROS_PER_SECOND)
            .trim_end_matches('0')
            .to_owned(),
    };
    format!(
        "TIMESTAMP '{year:04}-{month:02}-{day:02} {}{}'",
        clock.text(),
        offset_text(0)
    )
}

/// The proleptic Gregorian year, month and day `days` after 1970-01-01, as `days_from_civil` counts them.
pub(crate) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * march_month + 2) / 5 + 1;
    let month = (march_month + 2) % 12 + 1;
    (
        year_of_era + era * 400 + i64::from(month <= i64::from(FEBRUARY)),
        month,
        day,
    )
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
pub(crate) fn days_from_civil(year: i32, month: u32, day: u32) -> i32 {
    let year = if month <= FEBRUARY { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let march_based = if month > FEBRUARY { -3 } else { 9 };
    let month = i32::try_from(month).unwrap_or(1);
    let day = i32::try_from(day).unwrap_or(1);
    let day_of_year = (153 * (month + march_based) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

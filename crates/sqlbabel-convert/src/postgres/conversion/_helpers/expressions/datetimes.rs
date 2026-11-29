//! Dates, timestamps, times and intervals: literals folded by PostgreSQL's input rules, text columns read with guards, PostgreSQL's interval text, date arithmetic and the constructors.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::operators::coerced;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::outside_function;
use crate::postgres::conversion::constants::{
    DATE_FIELD_ERROR, DATE_RANGE, DATE_RANGE_ERROR, DATETIME_RULE, INTERVAL_AFTER_NEGATIVE,
    INTERVAL_MINUS_ONE, INTERVAL_UNITS, LAST_YEAR_BC, MICROS_PER_DAY, MICROS_PER_HOUR, MICROS_PER_MINUTE,
    MICROS_PER_SECOND, MIN_TIMESTAMP_MICROS, PLAIN_DATE_TEXT, PLAIN_TIME_TEXT,
    PLAIN_TIMESTAMP_TEXT, PLAIN_TIMESTAMPTZ_TEXT, TIME_FIELD_ERROR, TIMESTAMP_RANGE_ERROR,
    UNREAD_DATETIME_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// The infinite dates and timestamps, which PostgreSQL and DuckDB both write this way.
const INFINITIES: [&str; 2] = ["infinity", "-infinity"];

/// Text `HH:MM[:SS[.f]]` before 24:00 to the microsecond, or with `end_of_day` 24:00 itself.
fn plain_clock(text: &str, end_of_day: bool) -> bool {
    let (clock, fraction) = text.split_once('.').unwrap_or((text, ""));
    let fields: Vec<&str> = clock.split(':').collect();
    let two_digits = |field: &str| field.len() == 2 && field.bytes().all(|b| b.is_ascii_digit());
    if fields.len() < 2 || fields.len() > 3 || !fields.iter().all(|field| two_digits(field)) {
        return false;
    }
    if !fraction.is_empty() && (fields.len() < 3 || fraction.len() > 6 || !fraction.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    if text.ends_with('.') {
        return false;
    }
    let number = |index: usize| fields.get(index).map_or(0, |field| field.parse::<u32>().unwrap_or(99));
    let (hour, minute, second) = (number(0), number(1), number(2));
    match hour {
        24 => end_of_day && minute == 0 && second == 0 && fraction.bytes().all(|b| b == b'0'),
        _ => hour < 24 && minute < 60 && second < 60,
    }
}

/// Text `YYYY-MM-DD` from the year 0001 naming a day its month has.
fn plain_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = &text[range];
        part.bytes().all(|b| b.is_ascii_digit()).then(|| part.parse().ok())?
    };
    let (Some(year), Some(month), Some(day)) = (digits(0..4), digits(5..7), digits(8..10)) else {
        return false;
    };
    year >= 1 && (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    match month {
        2 => 28 + i64::from(leap),
        _ => 30 + (month + month / 8) % 2,
    }
}

/// Text `YYYY-MM-DD HH:MM[:SS[.f]]` with an optional UTC offset `[+-]HH[:MM]` when `zoned`.
fn plain_timestamp(text: &str, zoned: bool) -> bool {
    let Some((date, clock)) = text.split_once(' ') else {
        return false;
    };
    let clock = match zoned {
        true => match clock.rfind(['+', '-']) {
            Some(at) => {
                let offset = &clock[at + 1..];
                let (hours, minutes) = offset.split_once(':').unwrap_or((offset, "00"));
                let fits = |field: &str, below: u32| {
                    field.len() == 2
                        && field.bytes().all(|b| b.is_ascii_digit())
                        && field.parse::<u32>().is_ok_and(|value| value < below)
                };
                if !fits(hours, 16) || !fits(minutes, 60) {
                    return false;
                }
                &clock[..at]
            }
            None => clock,
        },
        false => clock,
    };
    plain_date(date) && plain_clock(clock, false)
}

/// PostgreSQL's interval text in the units both engines read alike, as months, days and microseconds.
fn interval_parts(text: &str) -> Option<(i32, i32, i64)> {
    let (mut months, mut days, mut micros) = (0i64, 0i64, 0i64);
    let words: Vec<&str> = text.split_whitespace().collect();
    if words == ["0"] {
        return Some((0, 0, 0));
    }
    let mut index = 0;
    while index < words.len() {
        let word = words[index];
        if word.contains(':') {
            if index + 1 != words.len() {
                return None;
            }
            let (negative, clock) = match word.strip_prefix('-') {
                Some(clock) => (true, clock),
                None => (false, word.strip_prefix('+').unwrap_or(word)),
            };
            let (whole, fraction) = clock.split_once('.').unwrap_or((clock, ""));
            let fields: Vec<&str> = whole.split(':').collect();
            if fields.len() != 3
                || fraction.len() > 6
                || !fraction.bytes().all(|b| b.is_ascii_digit())
                || !fields.iter().all(|field| !field.is_empty() && field.bytes().all(|b| b.is_ascii_digit()))
            {
                return None;
            }
            let (hours, minutes, seconds): (i64, i64, i64) =
                (fields[0].parse().ok()?, fields[1].parse().ok()?, fields[2].parse().ok()?);
            if minutes > 59 || seconds > 59 {
                return None;
            }
            let fraction: i64 = format!("{fraction:0<6}").parse().ok()?;
            let clock = hours
                .checked_mul(MICROS_PER_HOUR)?
                .checked_add(minutes * MICROS_PER_MINUTE + seconds * MICROS_PER_SECOND + fraction)?;
            micros = micros.checked_add(if negative { -clock } else { clock })?;
            index += 1;
            continue;
        }
        let unit = words.get(index + 1)?;
        let digits = word.strip_prefix(['-', '+']).unwrap_or(word);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let amount: i64 = word.parse().ok()?;
        let (_, (month_factor, day_factor, micro_factor)) = INTERVAL_UNITS
            .iter()
            .find(|(names, _)| names.contains(unit))?;
        months = months.checked_add(amount.checked_mul(*month_factor)?)?;
        days = days.checked_add(amount.checked_mul(*day_factor)?)?;
        micros = micros.checked_add(amount.checked_mul(*micro_factor)?)?;
        index += 2;
    }
    Some((i32::try_from(months).ok()?, i32::try_from(days).ok()?, micros))
}

/// An interval's parts as text DuckDB reads to the same months, days and microseconds.
fn interval_constant((months, days, micros): (i32, i32, i64)) -> String {
    let (years, months) = (months / 12, months % 12);
    let unit = |value: i64, word: &str| match value {
        0 => None,
        1 | -1 => Some(format!("{value} {word}")),
        _ => Some(format!("{value} {word}s")),
    };
    let mut parts: Vec<String> = [
        unit(i64::from(years), "year"),
        unit(i64::from(months), "month"),
        unit(i64::from(days), "day"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if micros != 0 || parts.is_empty() {
        let sign = if micros < 0 { "-" } else { "" };
        let magnitude = micros.unsigned_abs();
        let micro = magnitude % 1_000_000;
        let seconds = magnitude / 1_000_000;
        let mut clock = format!(
            "{sign}{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        );
        if micro != 0 {
            clock.push_str(&format!(".{micro:06}"));
        }
        parts.push(clock);
    }
    format!("INTERVAL {}", quoted_text(&parts.join(" ")))
}

/// The string literal `value` read as the date or time type `to`, `None` unless both engines read it alike.
pub(crate) fn datetime_literal(value: &str, to: PostgresType) -> Option<Emitted> {
    let infinite = INFINITIES.contains(&value);
    let plain = match to {
        PostgresType::Date => infinite || plain_date(value),
        PostgresType::Timestamp => infinite || plain_timestamp(value, false),
        PostgresType::Timestamptz => infinite || plain_timestamp(value, true),
        PostgresType::Time => plain_clock(value, true),
        PostgresType::Interval => {
            return interval_parts(value).map(|parts| typed(interval_constant(parts), to));
        }
        _ => return None,
    };
    plain.then(|| typed(format!("{} {}", to.duckdb_name(), quoted_text(value)), to))
}

/// The text column `x` read as the date or time type `to`: the spellings both engines read alike, raising on the rest.
pub(crate) fn read_datetime(x: &str, to: PostgresType) -> Option<Emitted> {
    let name = to.duckdb_name();
    let unread = format!("WHEN {x} IS NOT NULL THEN CAST(error('{UNREAD_DATETIME_ERROR}') AS {name})");
    let sql = match to {
        PostgresType::Date | PostgresType::Time => {
            let pattern = match to {
                PostgresType::Date => PLAIN_DATE_TEXT,
                _ => PLAIN_TIME_TEXT,
            };
            format!("(CASE WHEN regexp_full_match({x}, '{pattern}') THEN CAST({x} AS {name}) {unread} END)")
        }
        PostgresType::Timestamp | PostgresType::Timestamptz => {
            let pattern = match to {
                PostgresType::Timestamp => PLAIN_TIMESTAMP_TEXT,
                _ => PLAIN_TIMESTAMPTZ_TEXT,
            };
            format!(
                "(CASE WHEN regexp_full_match({x}, '{pattern}') THEN coalesce(TRY_CAST({x} AS {name}), \
                 CAST(error('{DATE_FIELD_ERROR}') AS {name})) {unread} END)"
            )
        }
        _ => return None,
    };
    Some(typed(sql, to))
}

/// An interval as PostgreSQL's text in the postgres style, which the recordings keep: DuckDB's own text with `mon` for `month`, `-1` taking a plural, and a `+` before a part after a negative one.
pub(crate) fn interval_text(sql: &str) -> String {
    format!(
        "regexp_replace(regexp_replace(replace(CAST({sql} AS VARCHAR), ' month', ' mon'), \
         '{INTERVAL_MINUS_ONE}', '-1 \\1s', 'g'), '{INTERVAL_AFTER_NEGATIVE}', '\\1 +\\2', 'g')"
    )
}

/// `date + integer`, `integer + date` or `date - integer`, raising beyond PostgreSQL's dates; an infinite date stays itself.
pub(crate) fn date_arithmetic(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let whole = |value: &Emitted| {
        matches!(
            value.data_type,
            PostgresType::Integer | PostgresType::SmallInt | PostgresType::Null
        )
    };
    let (date, days, symbol) = match (kind, left.data_type, right.data_type) {
        ("add", PostgresType::Date, _) if whole(right) => (left, right, "+"),
        ("add", _, PostgresType::Date) if whole(left) => (right, left, "+"),
        ("sub", PostgresType::Date, _) if whole(right) => (left, right, "-"),
        _ => return None,
    };
    let _rule = site.log.rule(DATETIME_RULE);
    let days = match coerced(days, PostgresType::Integer, kind) {
        Ok(days) => days,
        Err(refusal) => return Some(Err(refusal)),
    };
    let result = format!("{} {symbol} {days}", date.sql);
    Some(Ok(typed(
        date_in_range(&result, Some(&date.sql)),
        PostgresType::Date,
    )))
}

/// The date `sql` raising where PostgreSQL holds no such date; `base` infinite keeps an infinite result.
fn date_in_range(sql: &str, base: Option<&str>) -> String {
    let (first, last) = DATE_RANGE;
    let finite = base.map_or(String::new(), |base| format!("isfinite({base}) AND "));
    format!(
        "(CASE WHEN {finite}({sql}) NOT BETWEEN {first} AND {last} \
         THEN CAST(error('{DATE_RANGE_ERROR}') AS DATE) ELSE {sql} END)"
    )
}

/// An integer argument's value when it is a literal.
fn literal_integer(value: &Emitted) -> Option<i64> {
    match &value.literal {
        Some(Literal::Number(text)) => text.parse().ok(),
        _ => None,
    }
}

/// A date or time function: `isfinite` and the `make_` constructors.
pub(crate) fn datetime_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let wrong = || {
        Err(outside_function(
            name,
            format!(
                "PostgreSQL has no {name} of {}",
                args.iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ))
    };
    let integer = |value: &Emitted| {
        matches!(
            value.data_type,
            PostgresType::Integer | PostgresType::SmallInt | PostgresType::Null
        )
    };
    let seconds = |value: &Emitted| value.data_type.is_exact() || value.data_type.is_float() || value.data_type == PostgresType::Null;
    match name {
        "isfinite" => Some(match args {
            [value] if value.data_type.is_dated() => {
                let _rule = site.log.rule(DATETIME_RULE);
                Ok(typed(format!("isfinite({})", value.sql), PostgresType::Boolean))
            }
            [value] if value.data_type == PostgresType::Interval => {
                let _rule = site.log.rule(DATETIME_RULE);
                Ok(typed(
                    format!("({} IS NOT NULL OR NULL)", value.sql),
                    PostgresType::Boolean,
                ))
            }
            _ => wrong(),
        }),
        "make_date" => Some(match args {
            [year, month, day] if [year, month, day].iter().all(|value| integer(value)) => {
                let _rule = site.log.rule(DATETIME_RULE);
                make_date(year, month, day)
            }
            _ => wrong(),
        }),
        "make_time" => Some(match args {
            [hour, minute, second] if integer(hour) && integer(minute) && seconds(second) => {
                let _rule = site.log.rule(DATETIME_RULE);
                make_time(hour, minute, second)
            }
            _ => wrong(),
        }),
        "make_timestamp" | "make_timestamptz" => Some(match args {
            [year, month, day, hour, minute, second]
                if [year, month, day, hour, minute].iter().all(|value| integer(value))
                    && seconds(second) =>
            {
                let _rule = site.log.rule(DATETIME_RULE);
                make_timestamp(
                    (year, month, day),
                    (hour, minute, second),
                    name == "make_timestamptz",
                )
            }
            _ => wrong(),
        }),
        _ => None,
    }
}

/// The date fields as DuckDB takes them, the year before 1 being 0, and whether PostgreSQL accepts them.
fn date_fields(year: &Emitted, month: &Emitted, day: &Emitted) -> Result<((String, String, String), String), Refusal> {
    let (y, m, d) = (
        coerced(year, PostgresType::Integer, "make_date")?,
        coerced(month, PostgresType::Integer, "make_date")?,
        coerced(day, PostgresType::Integer, "make_date")?,
    );
    let shifted = match literal_integer(year) {
        Some(value) if value <= LAST_YEAR_BC => (value + 1).to_string(),
        Some(_) => y.clone(),
        None => format!("({y} + CAST({y} < 0 AS INTEGER))"),
    };
    let month_days = match (literal_integer(month), literal_integer(year)) {
        (Some(month), Some(year)) if (1..=12).contains(&month) => {
            days_in_month(if year <= LAST_YEAR_BC { year + 1 } else { year }, month).to_string()
        }
        _ => format!(
            "CASE WHEN {m} = 2 THEN 28 + CAST({shifted} % 4 = 0 AND ({shifted} % 100 <> 0 OR {shifted} % 400 = 0) AS INTEGER) \
             ELSE 30 + ({m} + {m} // 8) % 2 END"
        ),
    };
    let valid = format!("{y} <> 0 AND {m} BETWEEN 1 AND 12 AND {d} BETWEEN 1 AND {month_days}");
    Ok(((shifted, m, d), valid))
}

/// The time fields as DuckDB takes them, the seconds rounded to the microsecond as PostgreSQL's `rint` does, and whether PostgreSQL accepts them.
fn time_fields(hour: &Emitted, minute: &Emitted, second: &Emitted) -> Result<((String, String, String), String), Refusal> {
    let (h, mi, s) = (
        coerced(hour, PostgresType::Integer, "make_time")?,
        coerced(minute, PostgresType::Integer, "make_time")?,
        coerced(second, PostgresType::Double, "make_time")?,
    );
    let micros = format!("round_even({s} * {MICROS_PER_SECOND}, 0)");
    let valid = format!(
        "{h} BETWEEN 0 AND 24 AND {mi} BETWEEN 0 AND 59 AND {s} BETWEEN 0 AND 60 \
         AND (CAST({h} AS BIGINT) * 60 + {mi}) * {MICROS_PER_MINUTE} + {micros} <= {MICROS_PER_DAY}"
    );
    Ok(((h, mi, format!("{micros} / {MICROS_PER_SECOND}")), valid))
}

/// The fields' NULL test: PostgreSQL's constructors are strict.
fn all_present(fields: &[&Emitted]) -> String {
    fields
        .iter()
        .map(|field| format!("{} IS NOT NULL", field.sql))
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// `make_date(year, month, day)`: a negative year before Christ, raising on fields PostgreSQL rejects and beyond its dates.
fn make_date(year: &Emitted, month: &Emitted, day: &Emitted) -> Result<Emitted, Refusal> {
    let ((y, m, d), valid) = date_fields(year, month, day)?;
    let made = date_in_range(&format!("make_date({y}, {m}, {d})"), None);
    Ok(typed(
        format!(
            "(CASE WHEN {valid} THEN {made} WHEN {} THEN CAST(error('{DATE_FIELD_ERROR}') AS DATE) END)",
            all_present(&[year, month, day])
        ),
        PostgresType::Date,
    ))
}

/// `make_time(hour, minute, second)`, which may make 24:00:00, raising on fields PostgreSQL rejects.
fn make_time(hour: &Emitted, minute: &Emitted, second: &Emitted) -> Result<Emitted, Refusal> {
    let ((h, mi, s), valid) = time_fields(hour, minute, second)?;
    Ok(typed(
        format!(
            "(CASE WHEN {valid} THEN make_time({h}, {mi}, {s}) WHEN {} THEN CAST(error('{TIME_FIELD_ERROR}') AS TIME) END)",
            all_present(&[hour, minute, second])
        ),
        PostgresType::Time,
    ))
}

/// `make_timestamp` or, in the session's zone, `make_timestamptz`: the date's fields checked, then the time's, then PostgreSQL's first timestamp; DuckDB's own `make_timestamptz` reads a negative year a year off.
fn make_timestamp(
    (year, month, day): (&Emitted, &Emitted, &Emitted),
    (hour, minute, second): (&Emitted, &Emitted, &Emitted),
    zoned: bool,
) -> Result<Emitted, Refusal> {
    let ((y, m, d), date_valid) = date_fields(year, month, day)?;
    let ((h, mi, s), time_valid) = time_fields(hour, minute, second)?;
    let naive = format!("make_timestamp({y}, {m}, {d}, {h}, {mi}, {s})");
    let (made, to) = match zoned {
        true => (
            format!("CAST({naive} AS TIMESTAMPTZ)"),
            PostgresType::Timestamptz,
        ),
        false => (naive, PostgresType::Timestamp),
    };
    let name = to.duckdb_name();
    Ok(typed(
        format!(
            "(CASE WHEN {date_valid} AND {time_valid} THEN (CASE WHEN epoch_us({made}) < {MIN_TIMESTAMP_MICROS} \
             THEN CAST(error('{TIMESTAMP_RANGE_ERROR}') AS {name}) ELSE {made} END) \
             WHEN {} THEN CAST(error(CASE WHEN {date_valid} THEN '{TIME_FIELD_ERROR}' ELSE '{DATE_FIELD_ERROR}' END) AS {name}) END)",
            all_present(&[year, month, day, hour, minute, second])
        ),
        to,
    ))
}

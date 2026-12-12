//! Dates, timestamps, times and intervals: literals folded by PostgreSQL's input rules, text columns read with guards, PostgreSQL's interval text, date arithmetic and the constructors.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::literals::{
    double_constant, quoted_text, typed,
};
use crate::postgres::conversion::_helpers::expressions::operators::coerced;
use crate::postgres::conversion::_helpers::expressions::strings::is_text_like;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    outside_function, outside_syntax, refused_function,
};
use crate::postgres::conversion::constants::{
    CLOCK_CALLS, CLOCK_FIELD_DIGITS, CLOCK_MAX_FIELDS, CLOCK_MIN_FIELDS, CLOCK_UNITS,
    DATE_FIELD_ERROR, DATE_RANGE, DATE_RANGE_ERROR, DATE_TEXT_LENGTH, DATE_TOKENS, DATETIME_RULE,
    DATETIME_STAR, DAYS_PER_MONTH, DIVISION_ERROR, DUCKDB_LAST_EPOCH_SECONDS, DUCKDB_LAST_YEAR,
    EPOCH_SECONDS_RANGE, EPOCH_SIDE_YEARS, HOURS_PER_DAY, I64_MIN_FLOAT, INFINITE_AGE_ERROR,
    INFINITE_FACTOR_ERROR, INFINITE_INTERVAL_CONSTRUCT, INFINITE_INTERVAL_DIVERGENCE,
    INTERVAL_AFTER_NEGATIVE, INTERVAL_MINUS_ONE, INTERVAL_RANGE_ERROR, INTERVAL_TEXT_ERROR,
    INTERVAL_UNITS, INTERVAL_WORDS, ISO_INTERVAL_TEXT, LAST_YEAR_BC, MAKE_INTERVAL_FIELDS,
    MAKE_TIMESTAMPTZ, MAX_OFFSET_HOURS, MAX_TIMESTAMP_PRECISION, MICROS_PER_DAY, MICROS_PER_HOUR,
    MICROS_PER_MINUTE, MICROS_PER_SECOND, MICROSECOND_DIGITS, MIN_TIMESTAMP_MICROS,
    MINUTES_PER_HOUR, MONTH_STRIDE_ERROR, NAN_TIMESTAMP_ERROR, NEVER_IN_RANGE, OFFSET_TEXT,
    ORIGIN_RANGE_ERROR, PLAIN_DATE_TEXT, PLAIN_INTERVAL_TEXT, PLAIN_TIME_TEXT,
    PLAIN_TIMESTAMP_TEXT, PLAIN_TIMESTAMPTZ_TEXT, PLAIN_TIMETZ_TEXT, POSTGRES_EPOCH_SECONDS,
    POSTGRES_EPOCH_TEXT, SECONDS_FIELD, SECONDS_PER_DAY, SECONDS_PER_MINUTE,
    SESSION_ZONE_DIVERGENCE, STRIDE_ERROR, TIME_FIELD_ERROR, TIMESTAMP_RANGE_ERROR,
    TIMESTAMP_SPAN_DAYS, TIMESTAMP_SPAN_MONTHS, UNREAD_DATETIME_ERROR, UNREAD_DAYS_ERROR,
    UNREAD_STAMP_ERROR, UNREAD_ZONE_ERROR, UTC_ZONE, YEAR_DIGITS, ZONE_NAME_TEXT,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType, Scaling};

/// The infinite dates and timestamps, which PostgreSQL and DuckDB both write this way.
const INFINITIES: [&str; 2] = ["infinity", "-infinity"];

/// Text `HH:MM[:SS[.f]]` with an offset `+HH[:MM[:SS]]` or `-HH[:MM[:SS]]` of at most 15:59:59, as PostgreSQL reads it to a `time with time zone`, written `HH:MM:SS[.f]` with the offset as PostgreSQL writes it, which DuckDB reads alike; `None` for any other spelling, such as one without an offset, which PostgreSQL takes from the session's zone on the current date.
fn zoned_clock(text: &str) -> Option<String> {
    let at = text.rfind(['+', '-'])?;
    let (clock, offset) = text.split_at(at);
    if !plain_clock(clock, true) {
        return None;
    }
    let (sign, fields) = offset.split_at(1);
    let fields: Vec<&str> = fields.split(':').collect();
    let two_digits = |field: &&str| field.len() == CLOCK_FIELD_DIGITS && all_digits(field);
    if fields.len() > CLOCK_MAX_FIELDS || !fields.iter().all(two_digits) {
        return None;
    }
    let number = |index: usize| {
        fields
            .get(index)
            .map_or(0, |field| field.parse::<u32>().unwrap_or(99))
    };
    let (hours, minutes, seconds) = (number(0), number(1), number(2));
    if hours > MAX_OFFSET_HOURS || minutes >= MINUTES_PER_HOUR || seconds >= SECONDS_PER_MINUTE {
        return None;
    }
    let sign = match hours + minutes + seconds {
        0 => "+",
        _ => sign,
    };
    let mut written = format!("{sign}{hours:02}");
    if minutes != 0 || seconds != 0 {
        written.push_str(&format!(":{minutes:02}"));
    }
    if seconds != 0 {
        written.push_str(&format!(":{seconds:02}"));
    }
    let seconds_field = match clock.split(':').count() {
        CLOCK_MIN_FIELDS => ":00",
        _ => "",
    };
    Some(format!("{clock}{seconds_field}{written}"))
}

/// Text `HH:MM[:SS[.f]]` before 24:00 to the microsecond, or with `end_of_day` 24:00 itself.
fn plain_clock(text: &str, end_of_day: bool) -> bool {
    let (clock, fraction) = text.split_once('.').unwrap_or((text, ""));
    let fields: Vec<&str> = clock.split(':').collect();
    let two_digits = |field: &str| field.len() == CLOCK_FIELD_DIGITS && all_digits(field);
    if !(CLOCK_MIN_FIELDS..=CLOCK_MAX_FIELDS).contains(&fields.len())
        || !fields.iter().all(|field| two_digits(field))
    {
        return false;
    }
    if !fraction.is_empty()
        && (fields.len() < CLOCK_MAX_FIELDS
            || fraction.len() > MICROSECOND_DIGITS
            || !all_digits(fraction))
    {
        return false;
    }
    if text.ends_with('.') {
        return false;
    }
    let number = |index: usize| {
        fields
            .get(index)
            .map_or(0, |field| field.parse::<u32>().unwrap_or(99))
    };
    let (hour, minute, second) = (number(0), number(1), number(2));
    match hour {
        24 => end_of_day && minute == 0 && second == 0 && fraction.bytes().all(|b| b == b'0'),
        _ => hour < HOURS_PER_DAY && minute < MINUTES_PER_HOUR && second < SECONDS_PER_MINUTE,
    }
}

/// Text `YYYY-MM-DD` from the year 0001 naming a day its month has.
fn plain_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != DATE_TEXT_LENGTH || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = &text[range];
        let Ok(value) = part.parse() else {
            return None;
        };
        all_digits(part).then_some(value)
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
                    field.len() == CLOCK_FIELD_DIGITS
                        && all_digits(field)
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

/// PostgreSQL's interval text in the units both engines read alike, as months, days and microseconds; a unit given twice, by a clock too, is none.
pub(crate) fn interval_parts(text: &str) -> Option<(i32, i32, i64)> {
    let (mut months, mut days, mut micros) = (0i64, 0i64, 0i64);
    let clock_units = INTERVAL_UNITS.len() - CLOCK_UNITS..INTERVAL_UNITS.len();
    let mut seen = vec![false; INTERVAL_UNITS.len()];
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
            if fraction.len() > MICROSECOND_DIGITS || !all_digits(fraction) {
                return None;
            }
            let [Ok(hours), Ok(minutes), Ok(seconds)] =
                <[&str; CLOCK_MAX_FIELDS]>::try_from(fields)
                    .map_or([Err(()), Err(()), Err(())], |fields| {
                        fields.map(clock_field)
                    })
            else {
                return None;
            };
            if minutes >= MINUTES_PER_HOUR.into() || seconds >= SECONDS_PER_MINUTE.into() {
                return None;
            }
            if seen[clock_units.clone()].contains(&true) {
                return None;
            }
            seen[clock_units.clone()].fill(true);
            let Ok(fraction) = format!("{fraction:0<6}").parse::<i64>() else {
                return None;
            };
            let clock = hours.checked_mul(MICROS_PER_HOUR)?.checked_add(
                minutes * MICROS_PER_MINUTE + seconds * MICROS_PER_SECOND + fraction,
            )?;
            micros = micros.checked_add(if negative { -clock } else { clock })?;
            index += 1;
            continue;
        }
        let unit = words.get(index + 1)?;
        let digits = word.strip_prefix(['-', '+']).unwrap_or(word);
        if digits.is_empty() || !all_digits(digits) {
            return None;
        }
        let Ok(amount) = word.parse::<i64>() else {
            return None;
        };
        let position = INTERVAL_UNITS
            .iter()
            .position(|known| known.names.contains(unit))?;
        if std::mem::replace(&mut seen[position], true) {
            return None;
        }
        let factor = INTERVAL_UNITS[position];
        months = months.checked_add(amount.checked_mul(factor.months)?)?;
        days = days.checked_add(amount.checked_mul(factor.days)?)?;
        micros = micros.checked_add(amount.checked_mul(factor.micros)?)?;
        index += 2;
    }
    let (Ok(months), Ok(days)) = (i32::try_from(months), i32::try_from(days)) else {
        return None;
    };
    Some((months, days, micros))
}

/// Whether every byte of `text` is an ASCII digit, as for the empty text.
fn all_digits(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit())
}

/// A clock field of interval text: one or more digits.
fn clock_field(field: &str) -> Result<i64, ()> {
    match field.is_empty() || !all_digits(field) {
        true => Err(()),
        false => field.parse().map_err(|_| ()),
    }
}

/// An interval's parts as text DuckDB reads to the same months, days and microseconds.
pub(crate) fn interval_constant((months, days, micros): (i32, i32, i64)) -> String {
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
        PostgresType::Timetz => {
            return zoned_clock(value)
                .map(|text| typed(format!("CAST({} AS TIMETZ)", quoted_text(&text)), to));
        }
        PostgresType::Interval => {
            return match (interval_parts(value), malformed_interval(value)) {
                (Some(parts), _) => Some(typed(interval_constant(parts), to)),
                (None, true) => Some(typed(
                    format!(
                        "CAST(error('{ARGUMENT_REJECTED}: {INTERVAL_TEXT_ERROR}') AS INTERVAL)"
                    ),
                    to,
                )),
                (None, false) => None,
            };
        }
        _ => return None,
    };
    plain.then(|| typed(format!("{} {}", to.duckdb_name(), quoted_text(value)), to))
}

/// Whether PostgreSQL's interval input rejects `text` as one malformed field: letters then a digit, then letters and digits, between spaces. `ParseDateTime` reads it as one date field unless its letters are a word of `datetktbl`, and `DecodeInterval`'s number reading stops at its first letter; the ISO 8601 retry needs a `P` first.
fn malformed_interval(text: &str) -> bool {
    let field =
        text.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r'));
    let letters = field.bytes().take_while(u8::is_ascii_alphabetic).count();
    letters > 0
        && field
            .as_bytes()
            .get(letters)
            .is_some_and(u8::is_ascii_digit)
        && field.bytes().all(|byte| byte.is_ascii_alphanumeric())
        && !text.starts_with('P')
        && !DATE_TOKENS.contains(&field[..letters].to_ascii_lowercase().as_str())
}

/// The text column `x` read as the date or time type `to`: the spellings both engines read alike, raising on the rest.
pub(crate) fn read_datetime(x: &str, to: PostgresType) -> Option<Emitted> {
    let name = to.duckdb_name();
    let unread =
        format!("WHEN {x} IS NOT NULL THEN CAST(error('{UNREAD_DATETIME_ERROR}') AS {name})");
    let sql = match to {
        PostgresType::Date | PostgresType::Time | PostgresType::Timetz => {
            let pattern = match to {
                PostgresType::Date => PLAIN_DATE_TEXT,
                PostgresType::Timetz => PLAIN_TIMETZ_TEXT,
                _ => PLAIN_TIME_TEXT,
            };
            format!(
                "(CASE WHEN regexp_full_match({x}, '{pattern}') THEN CAST({x} AS {name}) {unread} END)"
            )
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

/// The text column `x` read as an interval: PostgreSQL's own text without `+`, raising where PostgreSQL rejects it (no letter or digit, or a last word no unit) and on the rest.
pub(crate) fn read_interval(x: &str) -> Emitted {
    typed(
        format!(
            "(CASE WHEN regexp_full_match({x}, '{PLAIN_INTERVAL_TEXT}') THEN CAST(replace({x}, '+', '') AS INTERVAL) \
             WHEN NOT regexp_matches({x}, '{ISO_INTERVAL_TEXT}') AND (NOT regexp_matches({x}, '[A-Za-z0-9]') \
             OR NOT regexp_full_match(left(regexp_extract(lower({x}), '([a-z]*)[^a-z0-9]*$', 1), 10), '{INTERVAL_WORDS}')) \
             THEN CAST(error('{ARGUMENT_REJECTED}: {INTERVAL_TEXT_ERROR}') AS INTERVAL) \
             WHEN {x} IS NOT NULL THEN CAST(error('{UNREAD_DATETIME_ERROR}') AS INTERVAL) END)"
        ),
        PostgresType::Interval,
    )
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

/// The literal of the operand that is no interval.
fn factor_literal(left: &Emitted, right: &Emitted) -> Option<Literal> {
    match left.data_type {
        PostgresType::Interval => right.literal.clone(),
        _ => left.literal.clone(),
    }
}

/// `interval * float8`, `float8 * interval` or `interval / float8` as `interval_mul` and `interval_div` compute it; a product with no finite literal factor is refused.
pub(crate) fn interval_scaling(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let literal: Option<f64> = number_literal(factor_literal(left, right).as_ref());
    let factor_type = |value: &Emitted| {
        value.data_type.is_float()
            || value.data_type.is_integral()
            || value.data_type == PostgresType::Null
            || (value.data_type.is_numeric() && literal.is_some_and(f64::is_finite))
    };
    let (interval, factor, op) = match (kind, left.data_type, right.data_type) {
        ("mul", PostgresType::Interval, _) if factor_type(right) => (left, right, Scaling::Times),
        ("mul", _, PostgresType::Interval) if factor_type(left) => (right, left, Scaling::Times),
        ("div", PostgresType::Interval, _) if factor_type(right) => (left, right, Scaling::Over),
        _ => return None,
    };
    if op == Scaling::Times && literal.is_some_and(f64::is_infinite) {
        return Some(Err(outside_syntax(
            DATETIME_STAR,
            "PostgreSQL makes an infinite interval of an infinite factor, and DuckDB holds none"
                .to_owned(),
        )));
    }
    let _rule = site.log.rule(DATETIME_RULE);
    let f = match (factor.data_type.is_numeric(), literal) {
        (true, Some(value)) => double_constant(value).sql,
        _ => match coerced(factor, PostgresType::Double, kind) {
            Ok(f) => f,
            Err(refusal) => return Some(Err(refusal)),
        },
    };
    let i = &interval.sql;
    let raise = |message: &str| format!("CAST(error('{message}') AS INTERVAL)");
    let scaled = scaled_interval(i, &f, op);
    if literal == Some(0.0) && op == Scaling::Over {
        return Some(Ok(typed(
            format!(
                "(CASE WHEN {i} IS NOT NULL THEN {} END)",
                raise(DIVISION_ERROR)
            ),
            PostgresType::Interval,
        )));
    }
    let mut guards: Vec<String> = Vec::new();
    if literal.is_none() && op == Scaling::Over {
        guards.push(format!("WHEN {f} = 0 THEN {}", raise(DIVISION_ERROR)));
    }
    if literal.is_none() && factor.data_type.is_float() {
        guards.push(format!(
            "WHEN isnan({f}) THEN {}",
            raise(INTERVAL_RANGE_ERROR)
        ));
        if op == Scaling::Times {
            site.log
                .divergence(INFINITE_INTERVAL_DIVERGENCE, INFINITE_INTERVAL_CONSTRUCT);
            guards.push(format!(
                "WHEN isinf({f}) THEN {}",
                raise(&format!(
                    "{INFINITE_INTERVAL_DIVERGENCE}: {INFINITE_FACTOR_ERROR}"
                ))
            ));
        }
    }
    let sql = match guards.is_empty() {
        true => scaled,
        false => format!(
            "(CASE WHEN {i} IS NULL OR {f} IS NULL THEN NULL {} ELSE {scaled} END)",
            guards.join(" ")
        ),
    };
    Some(Ok(typed(sql, PostgresType::Interval)))
}

/// The interval `i` times or over the DOUBLE `f`, as PostgreSQL's `interval_mul` computes it: months and days truncated, their fractions carried down as days and then seconds rounded to microseconds, raising past the interval's range; `f` is neither NaN nor infinite.
pub(crate) fn scaled_interval(i: &str, f: &str, op: Scaling) -> String {
    let raise = |message: &str| format!("CAST(error('{message}') AS INTERVAL)");
    let fits = |x: &str| format!("{x} >= -2147483648 AND {x} < 2147483648");
    let p = |part: &str| format!("(v['{part}'] {op} v['f'])");
    let (pm, pd, pt) = (p("m"), p("d"), p("t"));
    format!(
        "list_transform([{{'m': CAST(datepart('year', {i}) * 12 + datepart('month', {i}) AS DOUBLE), \
         'd': CAST(datepart('day', {i}) AS DOUBLE), \
         't': CAST(datepart('hour', {i}) * {MICROS_PER_HOUR} + datepart('minute', {i}) * {MICROS_PER_MINUTE} \
         + datepart('microseconds', {i}) AS DOUBLE), 'f': {f}}}], lambda v: \
         CASE WHEN NOT ({months} AND {days}) THEN {range} ELSE \
         list_transform([{{'m': trunc({pm}), 'd': trunc({pd}), \
         'r': round_even(({pm} - trunc({pm})) * {DAYS_PER_MONTH} * {MICROS_PER_SECOND}, 0) / {MICROS_PER_SECOND}}}], lambda w: \
         list_transform([round_even(({pd} - w['d'] + w['r'] - trunc(w['r'])) * {SECONDS_PER_DAY} * {MICROS_PER_SECOND}, 0) / {MICROS_PER_SECOND}], lambda s: \
         list_transform([{{'d': w['d'] + trunc(s / {SECONDS_PER_DAY}) + trunc(w['r']), \
         't': round_even({pt} + (s - trunc(s / {SECONDS_PER_DAY}) * {SECONDS_PER_DAY}) * {MICROS_PER_SECOND}, 0)}}], lambda y: \
         CASE WHEN NOT ({total_days} AND y['t'] >= -9223372036854775808 AND y['t'] < 9223372036854775808) THEN {range} \
         ELSE to_months(CAST(w['m'] AS INTEGER)) + to_days(CAST(y['d'] AS INTEGER)) + to_microseconds(CAST(y['t'] AS BIGINT)) END)[1])[1])[1] END)[1]",
        months = fits(&pm),
        days = fits(&pd),
        total_days = fits("y['d']"),
        range = raise(INTERVAL_RANGE_ERROR),
    )
}

/// An interval's months, days and microseconds of time as BIGINT, as DuckDB's `datepart` splits them.
fn interval_split(i: &str) -> (String, String, String) {
    (
        format!("(datepart('year', {i}) * 12 + datepart('month', {i}))"),
        format!("datepart('day', {i})"),
        format!(
            "(datepart('hour', {i}) * {MICROS_PER_HOUR} + datepart('minute', {i}) * {MICROS_PER_MINUTE} \
             + datepart('microseconds', {i}))"
        ),
    )
}

/// The interval of `months`, `days` and `micros`, each already within PostgreSQL's interval.
fn interval_of(months: &str, days: &str, micros: &str) -> String {
    format!(
        "to_months(CAST({months} AS INTEGER)) + to_days(CAST({days} AS INTEGER)) + to_microseconds(CAST({micros} AS BIGINT))"
    )
}

/// `timestamp ± interval` or `timestamptz ± interval`, and `interval + timestamp`, moved as `shifted_stamp` moves it.
pub(crate) fn stamp_arithmetic(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let stamp = |value: &Emitted| {
        matches!(
            value.data_type,
            PostgresType::Timestamp | PostgresType::Timestamptz
        )
    };
    let (x, i, symbol) = match (kind, left.data_type, right.data_type) {
        ("add", _, PostgresType::Interval) if stamp(left) => (left, right, "+"),
        ("sub", _, PostgresType::Interval) if stamp(left) => (left, right, "-"),
        ("add", PostgresType::Interval, _) if stamp(right) => (right, left, "+"),
        _ => return None,
    };
    let _rule = site.log.rule(DATETIME_RULE);
    Some(Ok(shifted_stamp(x, &i.sql, symbol)))
}

/// The timestamp `x` moved by `i` as PostgreSQL moves it: months, then local days, then time, each step raising out of PostgreSQL's range or as unread past DuckDB's.
fn shifted_stamp(x: &Emitted, i: &str, symbol: &str) -> Emitted {
    let t = &x.sql;
    let (months, days, time) = interval_split(i);
    let (by_months, by_days) = (
        format!("to_months(CAST({months} AS INTEGER))"),
        format!("to_days(CAST({days} AS INTEGER))"),
    );
    let (after_months, after_days, moved) = match x.data_type {
        PostgresType::Timestamptz => {
            let local = format!("CAST({t} AS TIMESTAMP)");
            let after_days =
                format!("CAST({local} {symbol} {by_months} {symbol} {by_days} AS TIMESTAMPTZ)");
            (
                format!("CAST({local} {symbol} {by_months} AS TIMESTAMPTZ)"),
                after_days.clone(),
                format!("{after_days} {symbol} to_microseconds(CAST({time} AS BIGINT))"),
            )
        }
        _ => (
            format!("{t} {symbol} {by_months}"),
            format!("{t} {symbol} {by_months} {symbol} {by_days}"),
            format!("{t} {symbol} {i}"),
        ),
    };
    let steps = [&after_months, &after_days, &moved];
    let held = steps
        .iter()
        .map(|step| format!("epoch_us(try({step})) >= {MIN_TIMESTAMP_MICROS}"))
        .collect::<Vec<_>>()
        .join(" AND ");
    let in_duckdb = steps
        .iter()
        .map(|step| format!("try({step}) IS NOT NULL"))
        .collect::<Vec<_>>()
        .join(" AND ");
    let past_postgres =
        format!("abs({months}) > {TIMESTAMP_SPAN_MONTHS} OR abs({days}) > {TIMESTAMP_SPAN_DAYS}");
    let negatable = match symbol {
        "-" => format!(
            " AND {months} <> -2147483648 AND {days} <> -2147483648 AND {time} <> -9223372036854775808"
        ),
        _ => String::new(),
    };
    typed(
        format!(
            "(CASE WHEN {t} IS NULL OR {i} IS NULL THEN NULL WHEN NOT isfinite({t}) THEN {t} WHEN {held}{negatable} THEN {moved} \
             ELSE CAST(error(CASE WHEN {in_duckdb} OR {past_postgres} THEN '{TIMESTAMP_RANGE_ERROR}' ELSE '{UNREAD_STAMP_ERROR}' END) AS {}) END)",
            x.data_type.duckdb_name()
        ),
        x.data_type,
    )
}

/// Whether `zone` is a time zone name both engines read alike.
fn plain_zone(zone: &str) -> bool {
    if zone == UTC_ZONE {
        return true;
    }
    let mut parts = zone.split('/');
    let area = parts.next().unwrap_or_default();
    let places: Vec<&str> = parts.collect();
    let capital = |part: &str| part.starts_with(|c: char| c.is_ascii_uppercase());
    capital(area)
        && area[1..].bytes().all(|b| b.is_ascii_lowercase())
        && area.len() > 1
        && !places.is_empty()
        && places
            .iter()
            .all(|place| capital(place) && place.len() > 1 && place_letters(place))
}

/// Whether a zone name's place holds only ASCII letters and underscores.
fn place_letters(place: &str) -> bool {
    place.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_')
}

/// `x AT TIME ZONE zone`, or `timezone(zone, x)`: a timestamp read in the zone, or a zoned one as the zone's local time. An infinite one stays infinite.
pub(crate) fn at_time_zone(
    x: &Emitted,
    zone: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let to = match x.data_type {
        PostgresType::Timestamp => PostgresType::Timestamptz,
        PostgresType::Timestamptz => PostgresType::Timestamp,
        _ => {
            return Err(outside_function(
                "timezone",
                format!("no rule converts AT TIME ZONE of {}", x.data_type.name()),
            ));
        }
    };
    if !matches!(zone.data_type, PostgresType::Text | PostgresType::Varchar) {
        return Err(outside_function(
            "timezone",
            format!("no rule reads a time zone of {}", zone.data_type.name()),
        ));
    }
    let _rule = site.log.rule(DATETIME_RULE);
    let (t, name) = (&x.sql, to.duckdb_name());
    let shifted = format!("timezone({}, {t})", zone.sql);
    let sql = match &zone.literal {
        Some(Literal::Text(text)) if plain_zone(text) => shifted,
        Some(Literal::Text(text)) => {
            return Err(outside_function(
                "timezone",
                format!("no rule shows DuckDB reads the time zone {text:?} as PostgreSQL does"),
            ));
        }
        _ => format!(
            "(CASE WHEN {z} IS NULL THEN NULL WHEN NOT isfinite({t}) THEN CAST({t} AS {name}) WHEN regexp_full_match({z}, '{ZONE_NAME_TEXT}') THEN {shifted} \
             WHEN {z} IS NOT NULL THEN CAST(error('{UNREAD_ZONE_ERROR}') AS {name}) END)",
            z = zone.sql
        ),
    };
    Ok(typed(sql, to))
}

/// `x AT LOCAL`, or `timezone(x)`: the session's zone, which DuckDB's casts between its timestamps take.
pub(crate) fn at_local(x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let to = match x.data_type {
        PostgresType::Timestamp => PostgresType::Timestamptz,
        PostgresType::Timestamptz => PostgresType::Timestamp,
        _ => {
            return Err(outside_function(
                "timezone",
                format!("no rule converts AT LOCAL of {}", x.data_type.name()),
            ));
        }
    };
    let _rule = site.log.rule(DATETIME_RULE);
    Ok(typed(
        format!("CAST({} AS {})", x.sql, to.duckdb_name()),
        to,
    ))
}

/// `date_bin(stride, source, origin)` as `timestamp_bin` computes it, toward the past; one raise names a row's first failing check, so the first such row raises.
fn date_bin(stride: &Emitted, source: &Emitted, origin: &Emitted) -> Emitted {
    let (s, x, o) = (&stride.sql, &source.sql, &origin.sql);
    let (months, days, time) = interval_split(s);
    let binned = format!(
        "list_transform([{{'s': CASE WHEN isfinite({o}) AND {months} = 0 THEN try({days} * {MICROS_PER_DAY} + {time}) ELSE 0 END, \
         'd': epoch_us({x}) - epoch_us({o})}}], lambda b: \
         CASE WHEN NOT isfinite({o}) OR {months} <> 0 OR b['s'] IS NULL OR b['s'] <= 0 THEN CAST(error(CASE WHEN NOT isfinite({o}) THEN '{ORIGIN_RANGE_ERROR}' \
         WHEN {months} <> 0 THEN '{ARGUMENT_REJECTED}: {MONTH_STRIDE_ERROR}' WHEN b['s'] IS NULL THEN '{INTERVAL_RANGE_ERROR}' \
         ELSE '{ARGUMENT_REJECTED}: {STRIDE_ERROR}' END) AS TIMESTAMP) \
         ELSE list_transform([epoch_us({o}) + b['d'] - b['d'] % b['s'] - CASE WHEN b['d'] % b['s'] < 0 THEN b['s'] ELSE 0 END], \
         lambda r: CASE WHEN r < {MIN_TIMESTAMP_MICROS} THEN CAST(error('{TIMESTAMP_RANGE_ERROR}') AS TIMESTAMP) \
         ELSE make_timestamp(r) END)[1] END)[1]"
    );
    typed(
        format!(
            "(CASE WHEN {s} IS NULL OR {x} IS NULL OR {o} IS NULL THEN NULL WHEN NOT isfinite({x}) THEN {x} ELSE {binned} END)"
        ),
        PostgresType::Timestamp,
    )
}

/// `to_timestamp(seconds)` as `float8_timestamptz` computes it: rounded to the microsecond from 2000, NaN raising, an infinity infinite.
fn to_timestamp(seconds: &Emitted) -> Result<Emitted, Refusal> {
    let s = coerced(seconds, PostgresType::Double, "to_timestamp")?;
    let (first, end) = EPOCH_SECONDS_RANGE;
    let epoch = POSTGRES_EPOCH_SECONDS;
    let raise = |message: &str| format!("CAST(error('{message}') AS TIMESTAMPTZ)");
    Ok(typed(
        format!(
            "(CASE WHEN isnan({s}) THEN {nan} WHEN {s} = 'Infinity' THEN TIMESTAMPTZ 'infinity' \
             WHEN {s} = '-Infinity' THEN TIMESTAMPTZ '-infinity' WHEN {s} < {first} OR {s} >= {end} THEN {range} \
             WHEN {s} >= {DUCKDB_LAST_EPOCH_SECONDS} THEN {unread} \
             ELSE timezone('UTC', make_timestamp(CAST(round_even(({s} - {epoch}) * {MICROS_PER_SECOND}, 0) AS BIGINT) \
             + {epoch_micros})) END)",
            nan = raise(&format!("{ARGUMENT_REJECTED}: {NAN_TIMESTAMP_ERROR}")),
            range = raise(TIMESTAMP_RANGE_ERROR),
            unread = raise(UNREAD_STAMP_ERROR),
            epoch_micros = epoch * MICROS_PER_SECOND,
        ),
        PostgresType::Timestamptz,
    ))
}

/// `justify_days`, `justify_hours` or `justify_interval` as PostgreSQL's C computes them, carrying 30 days into a month and 24 hours into a day.
fn justify(name: &str, interval: &Emitted) -> String {
    let (months, days, time) = interval_split(&interval.sql);
    let day = MICROS_PER_DAY;
    let month = DAYS_PER_MONTH;
    let start = format!("[{{'m': {months}, 'd': {days}, 't': {time}}}]");
    let step = |m: String, d: String, t: String| format!("{{'m': {m}, 'd': {d}, 't': {t}}}");
    let v = |field: &str| format!("v['{field}']");
    let (m, d, t) = (v("m"), v("d"), v("t"));
    let carry_days = step(
        format!("{m} + {d} // {month}"),
        format!("{d} % {month}"),
        t.clone(),
    );
    let fix_months = |strict: bool| {
        let (late, early) = match strict {
            true => (format!("{d} < 0"), format!("{d} > 0")),
            false => (
                format!("({d} < 0 OR ({d} = 0 AND {t} < 0))"),
                format!("({d} > 0 OR ({d} = 0 AND {t} > 0))"),
            ),
        };
        format!(
            "CASE WHEN {m} > 0 AND {late} THEN {} WHEN {m} < 0 AND {early} THEN {} ELSE v END",
            step(format!("{m} - 1"), format!("{d} + {month}"), t.clone()),
            step(format!("{m} + 1"), format!("{d} - {month}"), t.clone()),
        )
    };
    let carry_time = step(
        m.clone(),
        format!("{d} + {t} // {day}"),
        format!("{t} % {day}"),
    );
    let fix_days = format!(
        "CASE WHEN {d} > 0 AND {t} < 0 THEN {} WHEN {d} < 0 AND {t} > 0 THEN {} ELSE v END",
        step(m.clone(), format!("{d} - 1"), format!("{t} + {day}")),
        step(m.clone(), format!("{d} + 1"), format!("{t} - {day}")),
    );
    let checked = |field: &str, message: &str| {
        format!(
            "CASE WHEN {} NOT BETWEEN -2147483648 AND 2147483647 THEN error('{message}') ELSE v END",
            v(field)
        )
    };
    let field_check = |field: &str| checked(field, INTERVAL_RANGE_ERROR);
    let steps: Vec<String> = match name {
        "justify_days" => vec![carry_days, field_check("m"), fix_months(true)],
        "justify_hours" => vec![carry_time, field_check("d"), fix_days],
        _ => vec![
            format!(
                "CASE WHEN ({d} > 0 AND {t} > 0) OR ({d} < 0 AND {t} < 0) THEN {carry_days} ELSE v END"
            ),
            field_check("m"),
            carry_time,
            checked("d", UNREAD_DAYS_ERROR),
            carry_days.clone(),
            field_check("m"),
            fix_months(false),
            fix_days,
        ],
    };
    let mut sql = start;
    for step in steps {
        sql = format!("list_transform({sql}, lambda v: {step})");
    }
    format!(
        "list_transform({sql}, lambda v: {})[1]",
        interval_of(&m, &d, &t)
    )
}

/// `make_interval(years, months, weeks, days, hours, mins, secs)` with PostgreSQL's zero defaults, raising as PostgreSQL does on a field beyond its interval: `years * 12` and then `+ months` in 32 bits, the same for weeks and days, and `secs` finite and in microseconds, with the hours and minutes, in 64 bits. A field left out or the literal 0 drops out, and a check on literals alone is made here, so a plain call reads plainly; the hours and minutes alone always fit 64 bits. The check reads the seconds with TRY_CAST, so a NaN or an infinity there is NULL and fails it, as DuckDB's AND may read it before the test for one.
fn make_interval(args: &[Emitted]) -> Result<Emitted, Refusal> {
    if args.len() > MAKE_INTERVAL_FIELDS {
        return Err(outside_function(
            "make_interval",
            "make_interval takes at most seven arguments".to_owned(),
        ));
    }
    let mut fields: [Term; MAKE_INTERVAL_FIELDS] = Default::default();
    let mut present: Vec<String> = Vec::new();
    for (index, arg) in args.iter().enumerate() {
        let (target, name) = interval_field(index);
        let sql = format!("CAST({} AS {name})", coerced(arg, target, "make_interval")?);
        let value = match index {
            SECONDS_FIELD => literal_micros(arg),
            _ => literal_integer(arg).map(i128::from),
        };
        if value.is_none() {
            present.push(format!("{} IS NOT NULL", arg.sql));
        }
        if value != Some(0) {
            fields[index] = Some((sql, value));
        }
    }
    let [years, months, weeks, days, hours, mins, secs] = fields;
    let micros_of = |cast: &str| {
        secs.as_ref().map(|(sql, value)| {
            (
                format!("{cast}(round_even({sql} * {MICROS_PER_SECOND}, 0) AS BIGINT)"),
                *value,
            )
        })
    };
    let (secs_micros, secs_wide) = (micros_of("CAST"), micros_of("TRY_CAST"));
    let int32 = (i128::from(i32::MIN), i128::from(i32::MAX));
    let int64 = (i128::from(i64::MIN), i128::from(i64::MAX));
    let (years, weeks) = (scaled(years, 12), scaled(weeks, 7));
    let (hours, mins) = (
        scaled(hours, MICROS_PER_HOUR),
        scaled(mins, MICROS_PER_MINUTE),
    );
    let mut checks: Vec<String> = Vec::new();
    if years.is_some() {
        checks.extend(in_range(&[&years], int32));
        if months.is_some() {
            checks.extend(in_range(&[&years, &months], int32));
        }
    }
    if weeks.is_some() {
        checks.extend(in_range(&[&weeks], int32));
        if days.is_some() {
            checks.extend(in_range(&[&weeks, &days], int32));
        }
    }
    if let Some((sql, None)) = &secs {
        let micros = format!("round_even({sql} * {MICROS_PER_SECOND}, 0)");
        checks.push(format!(
            "NOT isinf({sql}) AND NOT isnan({sql}) AND {micros} >= -9223372036854775808 AND {micros} < 9223372036854775808"
        ));
    }
    if secs.is_some() && (hours.is_some() || mins.is_some()) {
        checks.extend(in_range(&[&hours, &mins, &secs_wide], int64));
    }
    let parts: Vec<String> = [
        summed(&[&years, &months]).map(|sql| format!("to_months(CAST({sql} AS INTEGER))")),
        summed(&[&weeks, &days]).map(|sql| format!("to_days(CAST({sql} AS INTEGER))")),
        summed(&[&hours, &mins, &secs_micros])
            .map(|sql| format!("to_microseconds(CAST({sql} AS BIGINT))")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let interval = match parts.is_empty() {
        true => "INTERVAL '0 seconds'".to_owned(),
        false => parts.join(" + "),
    };
    let error = format!("CAST(error('{INTERVAL_RANGE_ERROR}') AS INTERVAL)");
    let sql = match (checks.is_empty(), present.is_empty()) {
        (true, _) => interval,
        _ if checks.iter().any(|check| check == NEVER_IN_RANGE) => match present.is_empty() {
            true => error,
            false => format!("(CASE WHEN {} THEN {error} END)", present.join(" AND ")),
        },
        (false, true) => format!(
            "(CASE WHEN {} THEN {interval} ELSE {error} END)",
            checks.join(" AND ")
        ),
        (false, false) => format!(
            "(CASE WHEN {} THEN {interval} WHEN {} THEN {error} END)",
            checks.join(" AND "),
            present.join(" AND ")
        ),
    };
    Ok(typed(sql, PostgresType::Interval))
}

/// A term of a sum `make_interval` builds: its SQL and its value when a literal, `None` when it is 0.
type Term = Option<(String, Option<i128>)>;

/// The sum of `terms`, its literals folded, `None` when it is 0.
fn summed(terms: &[&Term]) -> Option<String> {
    let terms: Vec<&(String, Option<i128>)> =
        terms.iter().filter_map(|term| term.as_ref()).collect();
    let literal: i128 = terms.iter().filter_map(|(_, value)| *value).sum();
    let mut sql: Vec<String> = terms
        .iter()
        .filter(|(_, value)| value.is_none())
        .map(|(sql, _)| sql.clone())
        .collect();
    if literal != 0 {
        sql.push(literal.to_string());
    }
    match sql.is_empty() {
        true => None,
        false => Some(sql.join(" + ")),
    }
}

/// The check that `terms` sum within `bounds`, in 128 bits so the sum cannot overflow first: `None` when every term is a literal and they do, `FALSE` when they do not.
fn in_range(terms: &[&Term], bounds: (i128, i128)) -> Option<String> {
    let terms: Vec<&(String, Option<i128>)> =
        terms.iter().filter_map(|term| term.as_ref()).collect();
    let literal: Option<i128> = terms.iter().map(|(_, value)| *value).sum();
    if let Some(total) = literal {
        return match (bounds.0..=bounds.1).contains(&total) {
            true => None,
            false => Some(NEVER_IN_RANGE.to_owned()),
        };
    }
    let sum = terms
        .iter()
        .map(|(sql, value)| match value {
            Some(value) => format!("CAST({value} AS HUGEINT)"),
            None => format!("CAST({sql} AS HUGEINT)"),
        })
        .collect::<Vec<_>>()
        .join(" + ");
    Some(format!("{sum} BETWEEN {} AND {}", bounds.0, bounds.1))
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

/// The type `make_interval` reads its field at `index` as, and its DuckDB name: the seconds a double, the rest integers.
fn interval_field(index: usize) -> (PostgresType, &'static str) {
    match index {
        SECONDS_FIELD => (PostgresType::Double, "DOUBLE"),
        _ => (PostgresType::Integer, "BIGINT"),
    }
}

/// An integer argument's value when it is a literal.
fn literal_integer(value: &Emitted) -> Option<i64> {
    number_literal(value.literal.as_ref())
}

/// A number literal's value as `T`, `None` for any other literal or one `T` does not hold.
fn number_literal<T: std::str::FromStr>(literal: Option<&Literal>) -> Option<T> {
    let Some(Literal::Number(text)) = literal else {
        return None;
    };
    let Ok(value) = text.parse::<T>() else {
        return None;
    };
    Some(value)
}

/// `age(a, b)` or `age(b)`, from midnight of the current date, of timestamps of one type: DuckDB's `age` gives PostgreSQL's years, months, days and time, and raises for an infinite argument, whose infinite interval it cannot hold, unless the argument is a finite literal. `None` for a type PostgreSQL has no `age` of; a refusal for dates and for mixed types, which PostgreSQL casts in the session's zone.
fn age(args: &[Emitted], site: Site<'_>) -> Option<Result<Emitted, Refusal>> {
    use PostgresType as T;
    let unknown = |value: &Emitted| {
        value.data_type == T::Null
            || (value.data_type == T::Text && matches!(value.literal, Some(Literal::Text(_))))
    };
    let to = match args
        .iter()
        .find(|value| !unknown(value))
        .map(|value| value.data_type)
    {
        None => T::Timestamptz,
        Some(stamp @ (T::Timestamp | T::Timestamptz)) => stamp,
        Some(T::Date) => {
            return Some(Err(refused_function(
                "age",
                "no rule casts a date to timestamptz in the session's zone as PostgreSQL does"
                    .to_owned(),
            )));
        }
        Some(_) => return None,
    };
    let mut values: Vec<(String, bool)> = Vec::new();
    for value in args {
        let text = match &value.literal {
            Some(Literal::Text(text)) => Some(text.as_str()),
            _ => None,
        };
        let finite = text.is_some_and(|text| !INFINITIES.contains(&text));
        let read = match value.data_type {
            T::Null => (format!("CAST(NULL AS {})", to.duckdb_name()), true),
            data_type if data_type == to => (value.sql.clone(), finite_literal(&value.sql, to)),
            _ if unknown(value) => match text.and_then(|text| datetime_literal(text, to)) {
                Some(read) => (read.sql, finite),
                None => {
                    return Some(Err(refused_function(
                        "age",
                        format!(
                            "no rule reads this text as a {} as PostgreSQL does",
                            to.name()
                        ),
                    )));
                }
            },
            T::Date | T::Timestamp | T::Timestamptz => {
                return Some(Err(refused_function(
                    "age",
                    format!(
                        "no rule casts {} to {} in the session's zone as PostgreSQL does",
                        value.data_type.name(),
                        to.name()
                    ),
                )));
            }
            _ => return None,
        };
        values.push(read);
    }
    let _rule = site.log.rule(DATETIME_RULE);
    if let [_] = values.as_slice() {
        site.log.divergence(SESSION_ZONE_DIVERGENCE, "fn:AGE");
    }
    let call = match values.as_slice() {
        [(b, _)] if to == T::Timestamp => format!("age({b})"),
        [(b, _)] => format!(
            "age(CAST({} AS TIMESTAMPTZ), {b})",
            clock_call("current_date")
        ),
        [(a, _), (b, _)] => format!("age({a}, {b})"),
        _ => return None,
    };
    let checks: Vec<String> = values
        .iter()
        .filter(|(_, finite)| !finite)
        .map(|(sql, _)| format!("isinf({sql})"))
        .collect();
    let sql = match checks.is_empty() {
        true => call,
        false => format!(
            "(CASE WHEN {} THEN CAST(error('{INFINITE_AGE_ERROR}') AS INTERVAL) ELSE {call} END)",
            checks.join(" OR ")
        ),
    };
    Some(Ok(typed(sql, T::Interval)))
}

/// Whether `sql` is the literal `datetime_literal` writes of a finite `to`, such as `TIMESTAMP '2024-01-31 00:00'`.
fn finite_literal(sql: &str, to: PostgresType) -> bool {
    let prefix = format!("{} '", to.duckdb_name());
    sql.strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix('\''))
        .is_some_and(|text| {
            !text.contains('\'')
                && !INFINITIES.contains(&text)
                && datetime_literal(text, to).is_some_and(|read| read.sql == sql)
        })
}

/// `current_date`, `current_timestamp`, `localtimestamp`, `localtime` or `current_time` written without parentheses, or `now()`, `transaction_timestamp()` or `statement_timestamp()`: the start of the transaction in the session's zone, as the DuckDB calls in `CLOCK_CALLS` and its `now()` read it. `statement_timestamp()` is the statement's start, the same instant while each statement commits alone; an effect statement inside an explicit transaction that calls it is refused before it reaches here.
pub(crate) fn clock_value(name: &str, site: Site<'_>) -> Result<Emitted, Refusal> {
    site.log.divergence(
        SESSION_ZONE_DIVERGENCE,
        &format!("fn:{}", name.to_ascii_uppercase()),
    );
    let data_type = match name {
        "current_date" => PostgresType::Date,
        "current_timestamp" => PostgresType::Timestamptz,
        "localtimestamp" => PostgresType::Timestamp,
        "localtime" => PostgresType::Time,
        "current_time" => PostgresType::Timetz,
        "now" | "transaction_timestamp" | "statement_timestamp" => {
            let _rule = site.log.rule(DATETIME_RULE);
            return Ok(typed("now()".to_owned(), PostgresType::Timestamptz));
        }
        _ => {
            return Err(refused_function(
                name,
                format!("no rule converts {name} written without parentheses"),
            ));
        }
    };
    let _rule = site.log.rule(DATETIME_RULE);
    Ok(typed(clock_call(name).to_owned(), data_type))
}

/// The DuckDB call that reads clock keyword `name`.
fn clock_call(name: &str) -> &'static str {
    CLOCK_CALLS
        .iter()
        .find(|(keyword, _)| *keyword == name)
        .map_or("now()", |(_, call)| call)
}

/// `current_timestamp(p)`, `localtimestamp(p)`, `localtime(p)` or `current_time(p)`: the transaction's start rounded to `p` fractional-second digits as PostgreSQL's typmod rounding does, half up, since the clock reads after PostgreSQL's 2000 epoch. A time of day rounded past midnight is PostgreSQL's 24:00:00, where the rounded timestamp has reached the next day; `current_time(p)` is that time of day with the session zone's offset `current_time` carries. `p` is the literal PostgreSQL's grammar requires, folded here; six digits keep the value as it is.
pub(crate) fn rounded_clock_value(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let data_type = match name {
        "current_timestamp" => PostgresType::Timestamptz,
        "localtime" => PostgresType::Time,
        "current_time" => PostgresType::Timetz,
        _ => PostgresType::Timestamp,
    };
    let digits = match args {
        [arg] => number_literal::<u32>(arg.literal.as_ref())
            .filter(|digits| *digits <= MAX_TIMESTAMP_PRECISION),
        _ => None,
    };
    let Some(digits) = digits else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} of a precision other than 0 to 6 digits"),
        ));
    };
    let _rule = site.log.rule(DATETIME_RULE);
    site.log.divergence(
        SESSION_ZONE_DIVERGENCE,
        &format!("fn:{}", name.to_ascii_uppercase()),
    );
    if let PostgresType::Time | PostgresType::Timetz = data_type {
        let stamp = rounded_timestamp(
            clock_call("localtimestamp"),
            (PostgresType::Timestamp, digits),
            Some(true),
        );
        let time = format!(
            "CASE WHEN CAST({stamp} AS DATE) > {} THEN TIME '24:00:00' ELSE CAST({stamp} AS TIME) END",
            clock_call("current_date")
        );
        let sql = match (digits, data_type) {
            (MAX_TIMESTAMP_PRECISION, _) => clock_call(name).to_owned(),
            (_, PostgresType::Time) => time,
            _ => format!(
                "CAST(CAST({time} AS VARCHAR) || regexp_extract(CAST({} AS VARCHAR), '{OFFSET_TEXT}') AS TIMETZ)",
                clock_call("current_time")
            ),
        };
        return Ok(typed(sql, data_type));
    }
    Ok(typed(
        rounded_timestamp(clock_call(name), (data_type, digits), Some(true)),
        data_type,
    ))
}

/// The timestamp `sql` of `data_type` rounded to `digits` fractional-second digits as PostgreSQL's typmod rounding does: a value exactly on the half moves away from PostgreSQL's epoch, so up from 2000-01-01 and down before it. DuckDB's `time_bucket` of half a step later, less a microsecond before the epoch; `after_epoch` folds the side when it is known, and `sql` is itself at six digits.
pub(crate) fn rounded_timestamp(
    sql: &str,
    (data_type, digits): (PostgresType, u32),
    after_epoch: Option<bool>,
) -> String {
    let step = 10_u32.pow(6 - digits);
    let half = step / 2;
    let offset = match after_epoch {
        _ if step == 1 => return sql.to_owned(),
        Some(true) => format!("INTERVAL '{half} microseconds'"),
        Some(false) => format!("INTERVAL '{} microseconds'", half - 1),
        None => {
            let epoch = match data_type {
                PostgresType::Timestamptz => format!("TIMESTAMPTZ '{POSTGRES_EPOCH_TEXT}+00'"),
                _ => format!("TIMESTAMP '{POSTGRES_EPOCH_TEXT}'"),
            };
            format!(
                "CASE WHEN {sql} < {epoch} THEN INTERVAL '{} microseconds' ELSE INTERVAL '{half} microseconds' END",
                half - 1
            )
        }
    };
    format!("time_bucket(INTERVAL '{step} microseconds', {sql} + {offset})")
}

/// Which side of PostgreSQL's epoch a timestamp lies on in every zone, when its year shows it: `Some(true)` after, `Some(false)` before. It reads a text literal, or the typed literal `sql` such as `TIMESTAMP '1999-01-01 00:00:00'` that a cast of one folded to.
pub(crate) fn epoch_side(literal: Option<&Literal>, sql: &str) -> Option<bool> {
    let typed_text = ["TIMESTAMP '", "TIMESTAMPTZ '"]
        .iter()
        .find_map(|start| sql.strip_prefix(start)?.strip_suffix('\''))
        .filter(|text| !text.contains('\''));
    let text = match (literal, typed_text) {
        (Some(Literal::Text(text)), _) => text.as_str(),
        (_, Some(text)) => text,
        _ => return None,
    };
    let text = text.trim();
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if digits < YEAR_DIGITS
        || text.as_bytes().get(digits) != Some(&b'-')
        || text.to_ascii_uppercase().contains("BC")
    {
        return None;
    }
    let Ok(year) = text[..digits].parse::<u32>() else {
        return None;
    };
    let (before, after) = EPOCH_SIDE_YEARS;
    match year {
        year if year >= after => Some(true),
        year if year >= 1 && year <= before => Some(false),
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
    let seconds = |value: &Emitted| {
        value.data_type.is_exact()
            || value.data_type.is_float()
            || value.data_type == PostgresType::Null
    };
    match name {
        "isfinite" => Some(match args {
            [value] if value.data_type.is_dated() => {
                let _rule = site.log.rule(DATETIME_RULE);
                Ok(typed(
                    format!("isfinite({})", value.sql),
                    PostgresType::Boolean,
                ))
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
        "age" => Some(match args {
            [_] | [_, _] => age(args, site).unwrap_or_else(wrong),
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
                if [year, month, day, hour, minute]
                    .iter()
                    .all(|value| integer(value))
                    && seconds(second) =>
            {
                let _rule = site.log.rule(DATETIME_RULE);
                make_timestamp(
                    (year, month, day),
                    (hour, minute, second),
                    matches!(name, "make_timestamptz"),
                )
            }
            [_, _, _, _, _, _, _] if name == MAKE_TIMESTAMPTZ => Err(refused_function(
                name,
                "no rule reads make_timestamptz's time zone as PostgreSQL does".to_owned(),
            )),
            _ => wrong(),
        }),
        "date_add" | "date_subtract" => Some(match args {
            [x, i]
                if x.data_type == PostgresType::Timestamptz
                    && matches!(i.data_type, PostgresType::Interval | PostgresType::Null) =>
            {
                let _rule = site.log.rule(DATETIME_RULE);
                let symbol = match name {
                    "date_add" => "+",
                    _ => "-",
                };
                Ok(shifted_stamp(x, &i.sql, symbol))
            }
            _ => wrong(),
        }),
        "timezone" | "pg_catalog.timezone" => Some(match args {
            [x] => at_local(x, site),
            [zone, x] => at_time_zone(x, zone, site),
            _ => wrong(),
        }),
        "date_bin" => Some(match args {
            [stride, source, origin]
                if stride.data_type == PostgresType::Interval
                    && source.data_type == PostgresType::Timestamp
                    && origin.data_type == PostgresType::Timestamp =>
            {
                let _rule = site.log.rule(DATETIME_RULE);
                Ok(date_bin(stride, source, origin))
            }
            _ => wrong(),
        }),
        "to_timestamp" => match args {
            [seconds] if seconds.data_type.is_float() || seconds.data_type.is_exact() => {
                let _rule = site.log.rule(DATETIME_RULE);
                Some(to_timestamp(seconds))
            }
            [text, template] if is_text_like(text) && is_text_like(template) => None,
            _ => Some(wrong()),
        },
        "justify_days" | "justify_hours" | "justify_interval" => Some(match args {
            [interval] if interval.data_type == PostgresType::Interval => {
                let _rule = site.log.rule(DATETIME_RULE);
                Ok(typed(justify(name, interval), PostgresType::Interval))
            }
            _ => wrong(),
        }),
        "make_interval" => Some(match args.len() {
            0..=MAKE_INTERVAL_FIELDS
                if args.iter().enumerate().all(|(index, arg)| match index {
                    SECONDS_FIELD => seconds(arg),
                    _ => integer(arg),
                }) =>
            {
                let _rule = site.log.rule(DATETIME_RULE);
                make_interval(args)
            }
            _ => wrong(),
        }),
        _ => None,
    }
}

/// The date fields as DuckDB takes them, the year before 1 being 0, and whether PostgreSQL accepts them.
fn date_fields(
    year: &Emitted,
    month: &Emitted,
    day: &Emitted,
) -> Result<((String, String, String), String), Refusal> {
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
fn time_fields(
    hour: &Emitted,
    minute: &Emitted,
    second: &Emitted,
) -> Result<((String, String, String), String), Refusal> {
    let (h, mi, s) = (
        coerced(hour, PostgresType::Integer, "make_time")?,
        coerced(minute, PostgresType::Integer, "make_time")?,
        coerced(second, PostgresType::Double, "make_time")?,
    );
    let micros = format!("round_even({s} * {MICROS_PER_SECOND}, 0)");
    let valid = format!(
        "{h} BETWEEN 0 AND 24 AND {mi} BETWEEN 0 AND 59 AND {micros} BETWEEN 0 AND {} \
         AND (CAST({h} AS BIGINT) * 60 + {mi}) * {MICROS_PER_MINUTE} + {micros} <= {MICROS_PER_DAY}",
        MICROS_PER_MINUTE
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
            "(CASE WHEN {date_valid} AND {time_valid} THEN (CASE WHEN {y} > {DUCKDB_LAST_YEAR} THEN CAST(error('{UNREAD_STAMP_ERROR}') AS {name}) \
             WHEN epoch_us({made}) < {MIN_TIMESTAMP_MICROS} THEN CAST(error('{TIMESTAMP_RANGE_ERROR}') AS {name}) ELSE {made} END) \
             WHEN {} THEN CAST(error(CASE WHEN {date_valid} THEN '{TIME_FIELD_ERROR}' ELSE '{DATE_FIELD_ERROR}' END) AS {name}) END)",
            all_present(&[year, month, day, hour, minute, second])
        ),
        to,
    ))
}

/// The seconds literal `arg` of `make_interval` in whole microseconds, rounded half to even as PostgreSQL does, `None` for any other argument and for one beyond 64 bits.
fn literal_micros(arg: &Emitted) -> Option<i128> {
    let secs = number_literal::<f64>(arg.literal.as_ref())?;
    let micros = (secs * MICROS_PER_SECOND as f64).round_ties_even();
    (I64_MIN_FLOAT..-I64_MIN_FLOAT)
        .contains(&micros)
        .then_some(micros as i128)
}

/// The term `field` multiplied by `by`, its SQL and its literal value both.
fn scaled(field: Term, by: i64) -> Term {
    let (sql, value) = field?;
    Some((
        format!("{sql} * {by}"),
        value.map(|value| value * i128::from(by)),
    ))
}

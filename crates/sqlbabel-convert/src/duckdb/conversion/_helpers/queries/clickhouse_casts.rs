//! DuckDB casts over a ClickHouse input: VARCHAR input with each known value spelled so both engines parse it alike, and computed values cast only where both engines keep every value or both raise.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::temporal::unit_type;
use crate::duckdb::conversion::_helpers::queries::clickhouse::{Input, scalar, typed, unsupported};
use crate::duckdb::conversion::_helpers::queries::clickhouse_numeric::integer_decimal;
use crate::duckdb::conversion::_helpers::queries::clickhouse_times::clock_text;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, understood};
use crate::duckdb::conversion::constants::{
    CLICKHOUSE_TEXT_DOUBLE, CLOCK_FIELD_DIGITS, CLOCK_TEXT_LENGTH, DATE_TEXT_LENGTH, HOURS_PER_DAY,
    MAX_DECIMAL_PRECISION, MAX_EXPONENT_DIGITS, MAX_OFFSET_HOURS, MINUTES_PER_HOUR,
    SECONDS_PER_MINUTE,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// The first and last years ClickHouse's `Date32` and `DateTime64` hold.
const YEARS: std::ops::RangeInclusive<u32> = 1900..=2299;

/// The most significant digits and the largest power of ten a DOUBLE spelling may have, within which the spelling is a whole number below 2^53 scaled by an exact power of ten.
const EXACT_DIGITS: usize = 15;
const EXACT_POWER: i32 = 22;

/// A cast of the VARCHAR column `sql` to `dest`, or `None` when another rule owns `dest`.
pub(crate) fn text_cast(
    sql: &str,
    dest: DuckdbType,
    values: &[Constant],
    lenient: bool,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if !matches!(
        dest,
        DuckdbType::Unsigned { .. }
            | DuckdbType::Hugeint
            | DuckdbType::Double
            | DuckdbType::Decimal { .. }
            | DuckdbType::Boolean
            | DuckdbType::Date
            | DuckdbType::Timestamp
            | DuckdbType::TimestampTz
            | DuckdbType::Uuid
            | DuckdbType::Time
            | DuckdbType::Blob
    ) {
        return Ok(None);
    }
    let kind = if lenient { "try_cast" } else { "cast" };
    let mut fraction = 0;
    for value in values {
        let text = match value {
            Constant::Null => continue,
            Constant::Text(text) => text.as_str(),
            _ => return Err(unsupported(kind)),
        };
        let integral = matches!(dest, DuckdbType::Unsigned { .. } | DuckdbType::Hugeint);
        if lenient && integral && text.bytes().all(|b| b.is_ascii_alphabetic()) && !text.is_empty()
        {
            continue;
        }
        let fits = match dest {
            DuckdbType::Unsigned { bits } => {
                digits(text).then(|| text.parse::<u128>().is_ok_and(|n| n < 1_u128 << bits))
            }
            DuckdbType::Hugeint => {
                let magnitude = text.strip_prefix('-').unwrap_or(text);
                digits(magnitude).then(|| {
                    magnitude.trim_start_matches('0').len() <= usize::from(MAX_DECIMAL_PRECISION)
                })
            }
            DuckdbType::Double => Some(exact_double(text)),
            DuckdbType::Decimal { precision, scale } => decimal(text).map(|(whole, places)| {
                fraction = fraction.max(places);
                let carried = usize::from(places > usize::from(scale));
                let kept = whole + usize::from(scale) + carried;
                kept <= usize::from(precision)
                    && whole + places <= usize::from(MAX_DECIMAL_PRECISION)
            }),
            DuckdbType::Boolean => Some(matches!(
                text.to_ascii_lowercase().as_str(),
                "true" | "false" | "t" | "f" | "yes" | "no" | "y" | "n" | "1" | "0"
            )),
            DuckdbType::Date => Some(date(text)),
            DuckdbType::Timestamp => Some(timestamp(text, 9).is_some_and(str::is_empty)),
            DuckdbType::TimestampTz => Some(timestamp(text, 6).is_some_and(offset)),
            DuckdbType::Uuid => Some(uuid(text)),
            DuckdbType::Time => Some(clock_text(text)),
            DuckdbType::Blob if !text.bytes().all(|b| b.is_ascii() && b != b'\\') => {
                return Err(unsupported("BLOB cast of escaped or non-ASCII text"));
            }
            DuckdbType::Blob => Some(true),
            _ => None,
        };
        match fits {
            Some(true) => {}
            Some(false) => return Err(unsupported("cast range")),
            None => return Err(unsupported(kind)),
        }
    }
    let sql = match dest {
        DuckdbType::Unsigned { bits } if lenient => format!("toUInt{bits}OrNull({sql})"),
        DuckdbType::Hugeint if lenient => format!("toInt128OrNull({sql})"),
        DuckdbType::Double => typed(&format!("{CLICKHOUSE_TEXT_DOUBLE}{sql})"), dest)?,
        DuckdbType::Decimal { scale, .. } if fraction > usize::from(scale) => typed(
            &format!("round(toDecimal128({sql}, {fraction}), {scale})"),
            dest,
        )?,
        DuckdbType::TimestampTz => typed(
            &format!("parseDateTime64BestEffortOrNull({sql}, 6, 'Etc/UTC')"),
            dest,
        )?,
        _ => typed(sql, dest)?,
    };
    Ok(Some((sql, dest)))
}

/// Whether `text` is one or more ASCII digits.
fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// The digits before and after the point of `-?D+(.D+)?`.
fn decimal(text: &str) -> Option<(usize, usize)> {
    let magnitude = text.strip_prefix('-').unwrap_or(text);
    let (whole, places) = magnitude.split_once('.').unwrap_or((magnitude, ""));
    if !digits(whole) || (magnitude.contains('.') && !digits(places)) {
        return None;
    }
    Some((whole.trim_start_matches('0').len(), places.len()))
}

/// Whether `text` spells `-?D+(.D+)?(e-?D+)?` as at most 15 significant digits times a power of ten within 22, which every parser reads exactly as the nearest DOUBLE.
fn exact_double(text: &str) -> bool {
    let (mantissa, power) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let unsigned = power.strip_prefix('-').unwrap_or(power);
    if decimal(mantissa).is_none() || !digits(unsigned) || unsigned.len() > MAX_EXPONENT_DIGITS {
        return false;
    }
    let all: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let significant = all.trim_start_matches('0');
    let kept = significant.trim_end_matches('0');
    if kept.is_empty() {
        return true;
    }
    let places = mantissa.split_once('.').map_or(0, |(_, p)| p.len());
    let (Ok(power), Ok(places), Ok(dropped)) = (
        power.parse::<i32>(),
        i32::try_from(places),
        i32::try_from(significant.len() - kept.len()),
    ) else {
        return false;
    };
    kept.len() <= EXACT_DIGITS && (power - places + dropped).abs() <= EXACT_POWER
}

/// Whether `text` is a `YYYY-MM-DD` calendar date in ClickHouse's range.
fn date(text: &str) -> bool {
    let b = text.as_bytes();
    if !text.is_ascii() || b.len() != DATE_TEXT_LENGTH || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let (Some(year), Some(month), Some(day)) =
        (number(&text[..4]), number(&text[5..7]), number(&text[8..]))
    else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    YEARS.contains(&year) && (1..=last).contains(&day)
}

/// The text after a `YYYY-MM-DD HH:MM:SS` timestamp with at most `places` fractional digits, or `None` when `text` does not start with one; a zoned instant moves at most a day, so it must fall a year inside the range.
pub(crate) fn timestamp(text: &str, places: usize) -> Option<&str> {
    if !text.is_ascii() {
        return None;
    }
    let (day, rest) = (text.get(..DATE_TEXT_LENGTH)?, text.get(DATE_TEXT_LENGTH..)?);
    let clock = rest.strip_prefix(' ')?;
    let b = clock.as_bytes();
    if !date(day) || b.len() < CLOCK_TEXT_LENGTH || b[2] != b':' || b[5] != b':' {
        return None;
    }
    let (h, m, s) = (
        number(&clock[..2])?,
        number(&clock[3..5])?,
        number(&clock[6..8])?,
    );
    if !clock_fields(h, m, s) {
        return None;
    }
    let mut tail = &clock[8..];
    if let Some(after) = tail.strip_prefix('.') {
        let n = after.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 || n > places {
            return None;
        }
        tail = &after[n..];
    }
    let year = number(&text[..4])?;
    (year > *YEARS.start() && year < *YEARS.end() || tail.is_empty()).then_some(tail)
}

/// Whether `tail` is empty or a `+HH` or `+HH:MM` offset of at most 15 hours.
fn offset(tail: &str) -> bool {
    let Some(rest) = tail.strip_prefix(['+', '-']) else {
        return tail.is_empty();
    };
    let (hours, minutes) = rest.split_once(':').unwrap_or((rest, "00"));
    hours.len() == CLOCK_FIELD_DIGITS
        && minutes.len() == CLOCK_FIELD_DIGITS
        && number(hours).is_some_and(|h| h <= MAX_OFFSET_HOURS)
        && number(minutes).is_some_and(|m| i64::from(m) < MINUTES_PER_HOUR)
}

/// Whether `text` is a hyphenated `8-4-4-4-12` hexadecimal UUID.
fn uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12]) && groups.iter().all(|g| hex_digits(g))
}

/// Whether every character of `text` is a hexadecimal digit.
fn hex_digits(text: &str) -> bool {
    text.as_bytes().iter().all(u8::is_ascii_hexdigit)
}

/// Whether hours, minutes and seconds name a clock time before midnight.
pub(crate) fn clock_fields(h: u32, m: u32, s: u32) -> bool {
    i64::from(h) < HOURS_PER_DAY
        && i64::from(m) < MINUTES_PER_HOUR
        && i64::from(s) < SECONDS_PER_MINUTE
}

/// The value of an all-digit field, `None` past `u32`.
pub(crate) fn number(text: &str) -> Option<u32> {
    if !digits(text) {
        return None;
    }
    text.bytes().try_fold(0_u32, |n, b| {
        n.checked_mul(10)?.checked_add(u32::from(b - b'0'))
    })
}

/// A cast of a list column to a list or fixed-size array type, or `None` when `from` is no list. DuckDB raises where a list's length differs from the array's size or an element leaves a narrower integer type, both of which ClickHouse lets through, so every known list is checked.
pub(crate) fn list_cast(
    sql: &str,
    (from, dest): (DuckdbType, DuckdbType),
    values: &[Constant],
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let DuckdbType::List(from) = from else {
        return Ok(None);
    };
    let (to, size) = match dest {
        DuckdbType::List(to) => (to, None),
        DuckdbType::Array { element, size } => (element, Some(size)),
        _ => return Ok(None),
    };
    let limit = match (from.get(), to.get()) {
        (a, b) if a == b => None,
        (DuckdbType::Signed { .. }, DuckdbType::Signed { bits }) => Some(1_i128 << (bits - 1)),
        _ => return Err(unsupported("cast")),
    };
    for value in values {
        let items = match value {
            Constant::Null => continue,
            Constant::List(items) => items,
            _ => return Err(unsupported("cast")),
        };
        if size.is_some_and(|n| items.len() != n as usize) {
            return Err(unsupported("array size"));
        }
        for item in items {
            match (item, limit) {
                (_, None) | (Constant::Null, _) => {}
                (Constant::Int(n), Some(limit)) if (-limit..limit).contains(n) => {}
                (Constant::Int(_), Some(_)) => return Err(unsupported("cast range")),
                _ => return Err(unsupported("cast")),
            }
        }
    }
    Ok(Some((typed(sql, dest)?, dest)))
}

/// A cast of a computed value, whose values are unknown, so only a cast that keeps every value or raises where DuckDB raises converts: an integer, a whole DECIMAL or an integral DOUBLE narrowed by ClickHouse's raising `accurateCast`, a DECIMAL widened at its scale, a TINYINT as DOUBLE, a TIMESTAMP's day, and a UUID's or BOOLEAN's lowercase text.
pub(crate) fn computed_cast(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let node = understood(payload, "cast", &["this", "to"])?;
    if unit_type(field(node, "to")).is_some() {
        return Err(unsupported("timestamp precision"));
    }
    let (sql, ty) = scalar(field(node, "this"), input, log)?;
    let dest = target_type(field(node, "to"))?;
    let sql = match (ty, dest) {
        _ if ty == dest => sql,
        (DuckdbType::Signed { .. } | DuckdbType::Unsigned { .. }, DuckdbType::Signed { bits }) => {
            format!("accurateCast({sql}, 'Nullable(Int{bits})')")
        }
        (DuckdbType::Uuid, DuckdbType::Varchar) => format!("toString({sql})"),
        (
            DuckdbType::Signed { .. } | DuckdbType::Hugeint,
            DuckdbType::Decimal { precision, scale },
        ) => integer_decimal(&sql, precision, scale)?,
        (DuckdbType::Bit, DuckdbType::Varchar) => sql,
        (DuckdbType::Decimal { scale: 0, .. }, DuckdbType::Signed { bits }) => {
            format!("accurateCast({sql}, 'Nullable(Int{bits})')")
        }
        (DuckdbType::Double, DuckdbType::Signed { bits }) if integral(field(node, "this")) => {
            format!("accurateCast({sql}, 'Nullable(Int{bits})')")
        }
        (
            DuckdbType::Decimal { precision, scale },
            DuckdbType::Decimal {
                precision: wider,
                scale: same,
            },
        ) if scale == same && precision <= wider => sql,
        (DuckdbType::Signed { bits: 8 }, DuckdbType::Double)
        | (DuckdbType::Timestamp, DuckdbType::Date)
        | (DuckdbType::Boolean, DuckdbType::Varchar) => sql,
        _ => return Err(unsupported("cast")),
    };
    Ok((typed(&sql, dest)?, dest))
}

/// Whether a DOUBLE holds only whole values, or NaN and infinities, as a one-argument rounding call returns, so DuckDB's rounding cast to an integer and ClickHouse's truncating one agree.
fn integral(node: &Value) -> bool {
    let Some(call) = node.get("function").and_then(Value::as_object) else {
        return false;
    };
    let name = call["name"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        "round" | "floor" | "ceil" | "ceiling" | "trunc"
    ) && list(call, "args").len() == 1
}

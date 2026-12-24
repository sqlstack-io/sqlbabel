//! DuckDB's TIME, through `24:00:00`, as ClickHouse's `Time64(6)`, read as microseconds since midnight for every part, difference and shift.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{typed, unsupported};
use crate::duckdb::conversion::_helpers::queries::clickhouse_casts::{clock_fields, number};
use crate::duckdb::conversion::_helpers::queries::clickhouse_dates::unit_micros;
use crate::duckdb::conversion::constants::{
    CLOCK_TEXT_LENGTH, HOURS_PER_DAY, MAX_FRACTION_DIGITS, MICROS_PER_DAY,
};
use crate::duckdb::conversion::models::DuckdbType;

/// Microseconds in a minute, the span DuckDB's second, millisecond and microsecond parts count within.
const MICROS_PER_MINUTE: i64 = 60_000_000;

/// The microseconds since midnight of the `Time64` value `sql`.
fn micros(sql: &str) -> String {
    format!("toInt64(CAST({sql} AS Decimal64(6)) * 1000000)")
}

/// DuckDB's extract or date_part of a TIME; the hour of `24:00:00` is 24.
pub(crate) fn time_part(part: &str, sql: &str) -> Result<(String, DuckdbType), Refusal> {
    let m = micros(sql);
    let value = match part.to_ascii_lowercase().as_str() {
        "hour" | "hours" | "h" | "hr" | "hrs" => format!("intDiv({m}, 3600000000)"),
        "minute" | "minutes" | "m" | "min" | "mins" => format!("intDiv({m}, 60000000) % 60"),
        "second" | "seconds" | "s" | "sec" | "secs" => {
            format!("intDiv({m} % {MICROS_PER_MINUTE}, 1000000)")
        }
        "millisecond" | "milliseconds" | "ms" | "msec" | "msecs" => {
            format!("intDiv({m} % {MICROS_PER_MINUTE}, 1000)")
        }
        "microsecond" | "microseconds" | "us" | "usec" | "usecs" => {
            format!("{m} % {MICROS_PER_MINUTE}")
        }
        "epoch" => {
            return Ok((
                typed(&format!("{m} / 1000000"), DuckdbType::Double)?,
                DuckdbType::Double,
            ));
        }
        _ => return Err(unsupported("extract")),
    };
    Ok((
        typed(&format!("toInt64({value})"), DuckdbType::BIGINT)?,
        DuckdbType::BIGINT,
    ))
}

/// DuckDB's date_diff of two TIMEs, the `part` boundaries between them, or with `whole`, date_sub's count of whole `part`s from `a` to `b`, truncated toward zero.
pub(crate) fn time_diff(
    part: &str,
    (a, b): (&str, &str),
    whole: bool,
) -> Result<(String, DuckdbType), Refusal> {
    let unit = unit_micros(&part.to_ascii_lowercase()).ok_or_else(|| unsupported("date_diff"))?;
    let (ma, mb) = (micros(a), micros(b));
    let diff = match whole {
        true => format!("intDiv({mb} - {ma}, {unit})"),
        false => format!("intDiv({mb}, {unit}) - intDiv({ma}, {unit})"),
    };
    Ok((
        typed(&format!("toInt64({diff})"), DuckdbType::BIGINT)?,
        DuckdbType::BIGINT,
    ))
}

/// A TIME plus or minus an interval whose months, days and microseconds read as `parts`: DuckDB drops the months and days and wraps the clock around midnight, so `24:00:00` plus nothing is `00:00:00`; the day's microseconds divide as Int64, since ClickHouse's UInt64 would wrap a negative clock.
pub(crate) fn time_shift(
    sql: &str,
    parts: &[String; 3],
    subtract: bool,
) -> Result<(String, DuckdbType), Refusal> {
    let sign = if subtract { "-" } else { "+" };
    let shifted = format!(
        "positiveModulo({} {sign} {}, toInt64({MICROS_PER_DAY}))",
        micros(sql),
        parts[2]
    );
    let time = format!("toDecimal64({shifted}, 6) / 1000000");
    Ok((typed(&time, DuckdbType::Time)?, DuckdbType::Time))
}

/// Whether `text` is a time of day DuckDB and ClickHouse both read alike: `hh:mm:ss` with up to six fraction digits, before `24:00:00` or exactly it.
pub(crate) fn clock_text(text: &str) -> bool {
    let (clock, fraction) = text.split_once('.').unwrap_or((text, ""));
    let b = clock.as_bytes();
    let field = |range: std::ops::Range<usize>| clock.get(range).and_then(number);
    if b.len() != CLOCK_TEXT_LENGTH
        || b[2] != b':'
        || b[5] != b':'
        || fraction.len() > MAX_FRACTION_DIGITS
    {
        return false;
    }
    if text.contains('.') && (fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    match (field(0..2), field(3..5), field(6..8)) {
        (Some(h), Some(0), Some(0)) if i64::from(h) == HOURS_PER_DAY => {
            fraction.bytes().all(|b| b == b'0')
        }
        (Some(h), Some(m), Some(s)) => clock_fields(h, m, s),
        _ => false,
    }
}

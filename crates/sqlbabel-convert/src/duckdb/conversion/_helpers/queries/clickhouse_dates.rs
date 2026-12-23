//! DuckDB calendar functions over ClickHouse Date32 and DateTime64(6) values, which hold 1900 to 2299.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::temporal::{instant_literal, naive_instant};
use crate::duckdb::conversion::_helpers::queries::clickhouse::unsupported;
use crate::duckdb::conversion::constants::MICROS_PER_DAY;
use crate::duckdb::conversion::models::DuckdbType;

/// Date parts DuckDB derives from the year, the ISO week or the microseconds within the minute.
pub(crate) fn calendar_part(
    part: &str,
    sql: &str,
    ty: DuckdbType,
) -> Result<(String, DuckdbType), Refusal> {
    let micros = format!("positiveModulo(toUnixTimestamp64Micro({sql}), 60000000)");
    let bigint = match part.to_ascii_lowercase().as_str() {
        "century" => format!("intDiv(toYear({sql}) - 1, 100) + 1"),
        "decade" => format!("intDiv(toYear({sql}), 10)"),
        "millennium" => format!("intDiv(toYear({sql}) - 1, 1000) + 1"),
        "era" => format!("toYear({sql}) > 0"),
        "yearweek" => format!("toISOYear({sql}) * 100 + toISOWeek({sql})"),
        "microsecond" if ty != DuckdbType::Date => micros,
        "millisecond" if ty != DuckdbType::Date => format!("intDiv({micros}, 1000)"),
        _ => return Err(unsupported("extract")),
    };
    Ok((format!("toInt64({bigint})"), DuckdbType::BIGINT))
}

/// Microseconds in each sub-day unit DuckDB truncates and counts timestamps by.
fn unit_micros(part: &str) -> Option<i64> {
    Some(match part {
        "hour" | "hours" | "h" | "hr" | "hrs" => 3_600_000_000,
        "minute" | "minutes" | "m" | "min" | "mins" => 60_000_000,
        "second" | "seconds" | "s" | "sec" | "secs" => 1_000_000,
        "millisecond" | "milliseconds" | "ms" | "msec" | "msecs" => 1_000,
        "microsecond" | "microseconds" | "us" | "usec" | "usecs" => 1,
        _ => return None,
    })
}

/// `sql` microseconds rounded down to a multiple of `unit`, so instants before 1970 floor too.
fn floored(sql: &str, unit: i64) -> String {
    let micros = format!("toUnixTimestamp64Micro({sql})");
    format!("({micros} - positiveModulo({micros}, {unit}))")
}

/// DuckDB's date_trunc, a TIMESTAMP or, from a TIMESTAMPTZ, an instant in the Etc/UTC zone ClickHouse records as one; days are built with makeDate32 because toStartOf* results end in 2149.
pub(crate) fn truncated(
    part: &str,
    sql: &str,
    ty: DuckdbType,
) -> Result<(String, DuckdbType), Refusal> {
    let part = part.to_ascii_lowercase();
    let (stamp, zone) = match ty {
        DuckdbType::TimestampTz => (DuckdbType::TimestampTz, "Etc/UTC"),
        _ => (DuckdbType::Timestamp, "UTC"),
    };
    let day = match part.as_str() {
        "year" | "years" | "y" | "yr" | "yrs" => format!("makeDate32(toYear({sql}), 1, 1)"),
        "quarter" | "quarters" => format!("makeDate32(toYear({sql}), toQuarter({sql}) * 3 - 2, 1)"),
        "month" | "months" | "mon" | "mons" => {
            format!("makeDate32(toYear({sql}), toMonth({sql}), 1)")
        }
        "week" | "weeks" | "w" => format!("addDays(toDate32({sql}), 1 - toDayOfWeek({sql}))"),
        "day" | "days" | "d" | "dayofmonth" => format!("toDate32({sql})"),
        _ if ty != DuckdbType::Date => {
            let unit = unit_micros(&part).ok_or_else(|| unsupported("date_trunc"))?;
            return Ok((
                format!("fromUnixTimestamp64Micro({}, '{zone}')", floored(sql, unit)),
                stamp,
            ));
        }
        _ => return Err(unsupported("date_trunc")),
    };
    Ok((format!("toDateTime64({day}, 6, '{zone}')"), stamp))
}

/// DuckDB's date_diff: the `part` boundaries between `a` and `b`, weeks as whole seven-day spans.
pub(crate) fn boundaries(
    part: &str,
    (a, b): (&str, &str),
    ty: DuckdbType,
) -> Result<(String, DuckdbType), Refusal> {
    let part = part.to_ascii_lowercase();
    let months = |sql: &str, per: &str, f: &str| format!("(toYear({sql}) * {per} + {f}({sql}))");
    let days = format!("dateDiff('day', toDate32({a}), toDate32({b}))");
    let diff = match part.as_str() {
        "year" | "years" | "y" | "yr" | "yrs" => format!("toYear({b}) - toYear({a})"),
        "quarter" | "quarters" => {
            format!(
                "{} - {}",
                months(b, "4", "toQuarter"),
                months(a, "4", "toQuarter")
            )
        }
        "month" | "months" | "mon" | "mons" => {
            format!(
                "{} - {}",
                months(b, "12", "toMonth"),
                months(a, "12", "toMonth")
            )
        }
        "week" | "weeks" | "w" if ty == DuckdbType::Date => format!("intDiv({days}, 7)"),
        "day" | "days" | "d" | "dayofmonth" => days,
        _ if ty != DuckdbType::Date => {
            let unit = unit_micros(&part).ok_or_else(|| unsupported("date_diff"))?;
            format!(
                "intDiv({} - {}, {unit})",
                floored(b, unit),
                floored(a, unit)
            )
        }
        _ => return Err(unsupported("date_diff")),
    };
    Ok((format!("toInt64({diff})"), DuckdbType::BIGINT))
}

/// DuckDB's dayname or monthname, read from the calendar day because dateName rounds a DateTime64 fraction before 1970 into the next day.
pub(crate) fn calendar_name(unit: &str, sql: &str) -> (String, DuckdbType) {
    (
        format!("dateName('{unit}', toDate32({sql}))"),
        DuckdbType::Varchar,
    )
}

/// DuckDB's last_day, built with makeDate32 so December 2299 needs no day past the Date32 range.
pub(crate) fn last_day(sql: &str) -> (String, DuckdbType) {
    (
        format!(
            "if(toMonth({sql}) = 12, makeDate32(toYear({sql}), 12, 31), \
             addDays(makeDate32(toYear({sql}), least(toMonth({sql}) + 1, 12), 1), -1))"
        ),
        DuckdbType::Date,
    )
}

/// DuckDB's epoch_ms, which rounds the microseconds half away from zero.
pub(crate) fn epoch_ms(sql: &str) -> (String, DuckdbType) {
    let micros = format!("toUnixTimestamp64Micro({sql})");
    (
        format!("intDiv({micros} + if({micros} < 0, -500, 500), 1000)"),
        DuckdbType::BIGINT,
    )
}

/// A TIMESTAMPTZ constant's instant as UTC wall text, which a DateTime64(6) in a UTC zone reads back as the same instant; refused outside 1900 to 2299.
pub(crate) fn utc_text(sql: &str) -> Result<String, Refusal> {
    let range = || unsupported("calendar range");
    let text = sql
        .strip_prefix("TIMESTAMP '")
        .and_then(|s| s.strip_suffix('\''))
        .ok_or_else(range)?;
    let (wall, offset) = text.split_at(text.len().checked_sub(6).ok_or_else(range)?);
    let sign = match offset.as_bytes().first() {
        Some(b'+') => 1,
        Some(b'-') => -1,
        _ => return Err(range()),
    };
    let (hours, minutes) = offset[1..].split_once(':').ok_or_else(range)?;
    let minutes = hours.parse::<i64>().map_err(|_| range())? * 60
        + minutes.parse::<i64>().map_err(|_| range())?;
    let micros = naive_instant(wall).ok_or_else(range)? - sign * minutes * 60_000_000;
    if !(-25567..=120529).contains(&micros.div_euclid(MICROS_PER_DAY)) {
        return Err(range());
    }
    let utc = instant_literal(micros);
    Ok(utc
        .strip_prefix("TIMESTAMP '")
        .and_then(|s| s.strip_suffix("+00:00'"))
        .ok_or_else(range)?
        .to_owned())
}

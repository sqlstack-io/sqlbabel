//! DuckDB calendar functions over ClickHouse Date32 and DateTime64(6) values, which hold 1900 to 2299.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::temporal::{instant_literal, naive_instant};
use crate::duckdb::conversion::_helpers::queries::clickhouse::unsupported;
use crate::duckdb::conversion::constants::{
    HOURS_PER_DAY, MICROS_PER_DAY, MINUTES_PER_HOUR, MONTHS_PER_YEAR, SECONDS_PER_MINUTE,
    STRFTIME_NO_PAD,
};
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

/// Two-digit zero padding of `sql`, an integer.
fn padded(sql: &str, width: usize) -> String {
    format!("leftPad(toString({sql}), {width}, '0')")
}

/// The ClickHouse text one DuckDB strftime specifier writes for the DateTime64 `s`; `None` for one not proven.
fn specifier(spec: &str, s: &str, ty: DuckdbType) -> Option<String> {
    let day = format!("toDate32({s})");
    let doy = format!("(dateDiff('day', makeDate32(toYear({s}), 1, 1), {day}) + 1)");
    let sunday = format!("(toDayOfWeek({s}) % 7)");
    let hour12 = format!("if(toHour({s}) % 12 = 0, 12, toHour({s}) % 12)");
    Some(match spec {
        "Y" => format!("toString(toYear({s}))"),
        "y" => padded(&format!("toYear({s}) % 100"), 2),
        "G" => format!("toString(toISOYear({s}))"),
        "m" => padded(&format!("toMonth({s})"), 2),
        "d" => padded(&format!("toDayOfMonth({s})"), 2),
        "H" => padded(&format!("toHour({s})"), 2),
        "I" => padded(&hour12, 2),
        "M" => padded(&format!("toMinute({s})"), 2),
        "S" => padded(&format!("toSecond({s})"), 2),
        "-m" => format!("toString(toMonth({s}))"),
        "-d" => format!("toString(toDayOfMonth({s}))"),
        "-H" => format!("toString(toHour({s}))"),
        "-M" => format!("toString(toMinute({s}))"),
        "-S" => format!("toString(toSecond({s}))"),
        "f" => padded(
            &format!("positiveModulo(toUnixTimestamp64Micro({s}), 1000000)"),
            6,
        ),
        "p" => format!("if(toHour({s}) < 12, 'AM', 'PM')"),
        "j" => padded(&doy, 3),
        "U" => padded(&format!("intDiv({doy} + 6 - {sunday}, 7)"), 2),
        "W" => padded(&format!("intDiv({doy} + 6 - (toDayOfWeek({s}) - 1), 7)"), 2),
        "u" => format!("toString(toDayOfWeek({s}))"),
        "w" => format!("toString({sunday})"),
        "A" => format!("dateName('weekday', {day})"),
        "a" => format!("substring(dateName('weekday', {day}), 1, 3)"),
        "B" => format!("dateName('month', {day})"),
        "b" => format!("substring(dateName('month', {day}), 1, 3)"),
        "z" => "'+00'".to_owned(),
        "Z" if ty == DuckdbType::TimestampTz => "'UTC'".to_owned(),
        "Z" => "''".to_owned(),
        "%" => "'%'".to_owned(),
        _ => return None,
    })
}

/// DuckDB's strftime with the constant `format`, built from specifiers whose text is proven; NULL in, NULL out.
pub(crate) fn formatted(
    format: &str,
    sql: &str,
    ty: DuckdbType,
) -> Result<(String, DuckdbType), Refusal> {
    let s = match ty {
        DuckdbType::Date => format!("toDateTime64({sql}, 6, 'UTC')"),
        _ => sql.to_owned(),
    };
    let mut pieces: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            text.push(c);
            continue;
        }
        let mut spec: String = chars.next().map(String::from).unwrap_or_default();
        if spec == STRFTIME_NO_PAD {
            spec.extend(chars.next());
        }
        let piece = specifier(&spec, &s, ty).ok_or_else(|| unsupported("strftime"))?;
        if !text.is_empty() {
            pieces.push(format!(
                "'{}'",
                text.replace('\\', "\\\\").replace('\'', "\\'")
            ));
            text.clear();
        }
        pieces.push(piece);
    }
    if !text.is_empty() {
        pieces.push(format!(
            "'{}'",
            text.replace('\\', "\\\\").replace('\'', "\\'")
        ));
    }
    if pieces.is_empty() || format.contains('\0') {
        return Err(unsupported("strftime"));
    }
    Ok((
        format!("if({sql} IS NULL, NULL, concat({}))", pieces.join(", ")),
        DuckdbType::Varchar,
    ))
}

/// A strptime format the writer reads: its shape as digit and separator bytes, and where each field sits.
struct Shape {
    /// `9` for a digit, any other byte for itself.
    pattern: &'static str,
    /// The start and length of the year, month, day, hour, minute and second, `None` for zero.
    fields: [Option<(usize, usize)>; 6],
}

fn shape(format: &str) -> Option<Shape> {
    Some(match format {
        "%Y-%m-%d %H:%M:%S" => Shape {
            pattern: "9999-99-99 99:99:99",
            fields: [
                Some((1, 4)),
                Some((6, 2)),
                Some((9, 2)),
                Some((12, 2)),
                Some((15, 2)),
                Some((18, 2)),
            ],
        },
        "%Y-%m-%d" => Shape {
            pattern: "9999-99-99",
            fields: [Some((1, 4)), Some((6, 2)), Some((9, 2)), None, None, None],
        },
        "%d/%m/%Y" => Shape {
            pattern: "99/99/9999",
            fields: [Some((7, 4)), Some((4, 2)), Some((1, 2)), None, None, None],
        },
        _ => return None,
    })
}

/// The fields of `text` read by `shape`, if it has the shape exactly.
fn fields(shape: &Shape, text: &str) -> Option<[u32; 6]> {
    let bytes = text.as_bytes();
    if bytes.len() != shape.pattern.len()
        || !shape.pattern.bytes().zip(bytes).all(|(p, b)| match p {
            b'9' => b.is_ascii_digit(),
            _ => p == *b,
        })
    {
        return None;
    }
    let mut out = [0u32; 6];
    for (slot, field) in out.iter_mut().zip(shape.fields) {
        if let Some((start, len)) = field {
            *slot = text.as_bytes()[start - 1..start - 1 + len]
                .iter()
                .fold(0, |n, b| n * 10 + u32::from(b - b'0'));
        }
    }
    Some(out)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 30 + (month + month / 8) % 2,
    }
}

/// Whether DuckDB reads `f` as a real instant, and whether ClickHouse can hold it.
fn reading(f: [u32; 6]) -> (bool, bool) {
    let [y, m, d, h, mi, s] = f;
    let real = (1..=MONTHS_PER_YEAR).contains(&i64::from(m))
        && d >= 1
        && d <= days_in_month(y, m)
        && i64::from(h) < HOURS_PER_DAY
        && i64::from(mi) < MINUTES_PER_HOUR
        && i64::from(s) < SECONDS_PER_MINUTE;
    (real, (1900..=2299).contains(&y))
}

/// DuckDB's strptime or try_strptime over text `sql`, checking each field in SQL and refusing input DuckDB reads otherwise.
pub(crate) fn parsed(
    sql: &str,
    formats: &[String],
    values: &[Option<String>],
    trying: bool,
) -> Result<(String, DuckdbType), Refusal> {
    let kind = if trying { "try_strptime" } else { "strptime" };
    let shapes: Vec<Shape> = formats
        .iter()
        .map(|f| shape(f))
        .collect::<Option<_>>()
        .filter(|s: &Vec<Shape>| !s.is_empty())
        .ok_or_else(|| unsupported(kind))?;
    for text in values.iter().flatten() {
        let read = shapes
            .iter()
            .filter_map(|s| fields(s, text))
            .map(reading)
            .find(|(real, _)| *real);
        match read {
            Some((_, true)) => {}
            Some((_, false)) => return Err(unsupported("calendar range")),
            None if trying && shapes.iter().any(|s| fields(s, text).is_some()) => {}
            None if trying && !text.bytes().any(|b| b.is_ascii_digit()) => {}
            None => return Err(unsupported(kind)),
        }
    }
    let mut branches: Vec<String> = Vec::new();
    for s in &shapes {
        let part = |i: usize| match s.fields[i] {
            Some((start, len)) => format!("toInt32OrZero(substring({sql}, {start}, {len}))"),
            None => "0".to_owned(),
        };
        let (y, m, d, h, mi, sec) = (part(0), part(1), part(2), part(3), part(4), part(5));
        let pattern: String = s
            .pattern
            .chars()
            .map(|c| {
                if c == '9' {
                    "[0-9]".to_owned()
                } else {
                    c.to_string()
                }
            })
            .collect();
        let leap = format!("({y} % 4 = 0 AND ({y} % 100 != 0 OR {y} % 400 = 0))");
        let month_days = format!("if({m} = 2, 28 + {leap}, 30 + ({m} + intDiv({m}, 8)) % 2)");
        branches.push(format!(
            "match({sql}, '^{pattern}$') AND {y} BETWEEN 1900 AND 2299 AND {m} BETWEEN 1 AND 12 \
             AND {d} BETWEEN 1 AND {month_days} AND {h} < 24 AND {mi} < 60 AND {sec} < 60"
        ));
        branches.push(format!(
            "addSeconds(toDateTime64(makeDate32({y}, {m}, {d}), 6, 'UTC'), {h} * 3600 + {mi} * 60 + {sec})"
        ));
    }
    Ok((
        format!("multiIf({}, NULL)", branches.join(", ")),
        DuckdbType::Timestamp,
    ))
}

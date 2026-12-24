//! DuckDB calendar functions over ClickHouse Date32 and DateTime64(6) values, which hold 1900 to 2299.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::temporal::{
    civil_from_days, days_from_civil, days_in_month, instant_literal, naive_instant,
};
use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, interval_operand, literal, scalar, temporal_text, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::support::tree::{field, understood};
use crate::duckdb::conversion::constants::{
    BUCKET_ORIGIN_DAY, BUCKET_ORIGIN_YEAR, CLICKHOUSE_FIRST_DAY, CLICKHOUSE_INTERVAL_TUPLE,
    CLICKHOUSE_LAST_DAY, HOURS_PER_DAY, JULIAN_DAY_OF_UNIX_EPOCH, MICROS_PER_DAY, MICROS_PER_HOUR,
    MICROS_PER_MILLISECOND, MICROS_PER_MINUTE, MICROS_PER_SECOND, MINUTES_PER_HOUR,
    MONTHS_PER_YEAR, NANOS_PER_MICRO, SECONDS_PER_DAY, SECONDS_PER_MINUTE, SECONDS_PER_MONTH,
    SECONDS_PER_YEAR, STRFTIME_NO_PAD,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Span};

/// Date parts DuckDB derives from the year, the ISO week or the microseconds within the minute.
pub(crate) fn calendar_part(
    part: &str,
    sql: &str,
    ty: DuckdbType,
) -> Result<(String, DuckdbType), Refusal> {
    let micros = format!("positiveModulo(toUnixTimestamp64Micro({sql}), 60000000)");
    let part = part.to_ascii_lowercase();
    if let Some(double) = epoch_part(&part, sql, ty) {
        return Ok((double, DuckdbType::Double));
    }
    let bigint = match part.as_str() {
        "century" => format!("intDiv(toYear({sql}) - 1, 100) + 1"),
        "decade" => format!("intDiv(toYear({sql}), 10)"),
        "millennium" => format!("intDiv(toYear({sql}) - 1, 1000) + 1"),
        "era" => format!("toYear({sql}) > 0"),
        "yearweek" => format!("toISOYear({sql}) * 100 + toISOWeek({sql})"),
        "microsecond" if ty != DuckdbType::Date => micros,
        "millisecond" if ty != DuckdbType::Date => format!("intDiv({micros}, 1000)"),
        "timezone" | "timezone_hour" | "timezone_minute" if ty != DuckdbType::Date => {
            format!("toYear({sql}) * 0")
        }
        _ => return Err(unsupported("extract")),
    };
    Ok((format!("toInt64({bigint})"), DuckdbType::BIGINT))
}

/// DuckDB's epoch seconds and Julian day, DOUBLEs that keep the fraction of a timestamp's day; the Julian day divides by an Int64, since an unsigned divisor would wrap a negative dividend.
fn epoch_part(part: &str, sql: &str, ty: DuckdbType) -> Option<String> {
    let julian_epoch = JULIAN_DAY_OF_UNIX_EPOCH;
    Some(match (part, ty) {
        ("epoch", DuckdbType::Date) => {
            format!("toFloat64(toInt64(toInt32({sql})) * {SECONDS_PER_DAY})")
        }
        ("epoch", _) => format!("toUnixTimestamp64Micro({sql}) / {MICROS_PER_SECOND}"),
        ("julian", DuckdbType::Date) => format!("toFloat64(toInt32({sql}) + {julian_epoch})"),
        ("julian", _) => {
            let micros = format!("toUnixTimestamp64Micro({sql})");
            let within = format!("positiveModulo({micros}, toInt64({MICROS_PER_DAY}))");
            format!(
                "toFloat64({within}) / {MICROS_PER_DAY} \
                 + toFloat64(intDiv({micros} - {within}, {MICROS_PER_DAY}) + {julian_epoch})"
            )
        }
        _ => return None,
    })
}

/// DuckDB's epoch_ns, which raises past 2262-04-11 where nanoseconds overflow a BIGINT, as accurateCast does.
pub(crate) fn epoch_ns(sql: &str, ty: DuckdbType) -> (String, DuckdbType) {
    let nanos = if ty == DuckdbType::Date {
        format!(
            "toInt128(toInt32({sql})) * {}",
            SECONDS_PER_DAY * MICROS_PER_SECOND * NANOS_PER_MICRO
        )
    } else {
        format!("toInt128(toUnixTimestamp64Micro({sql})) * {NANOS_PER_MICRO}")
    };
    (
        format!("accurateCast({nanos}, 'Nullable(Int64)')"),
        DuckdbType::BIGINT,
    )
}

/// DuckDB's days_in_month, read from last_day so December 2299 stays inside Date32.
pub(crate) fn month_days(sql: &str) -> (String, DuckdbType) {
    let (last, _) = last_day(sql);
    (format!("toInt64(toDayOfMonth({last}))"), DuckdbType::BIGINT)
}

/// DuckDB's isfinite and isinf over a date or timestamp, which ClickHouse holds only finite: NULL stays NULL.
pub(crate) fn finite(name: &str, sql: &str) -> (String, DuckdbType) {
    let value = u8::from(matches!(name, "isfinite"));
    (
        format!("toBool(toYear({sql}) * 0 + {value})"),
        DuckdbType::Boolean,
    )
}

/// Microseconds in each sub-day unit DuckDB truncates and counts timestamps by.
pub(crate) fn unit_micros(part: &str) -> Option<i64> {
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

/// Whether DuckDB reads `f` as a real instant, and whether ClickHouse can hold it.
fn reading(f: [u32; 6]) -> (bool, bool) {
    let [y, m, d, h, mi, s] = f;
    let real = (1..=MONTHS_PER_YEAR).contains(&i64::from(m))
        && d >= 1
        && i32::try_from(y).is_ok_and(|y| d <= days_in_month(y, m))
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

/// An INTERVAL input cell as the months, days and microseconds tuple the writer stores it in.
pub(crate) fn interval_cell(value: &Constant) -> Result<String, Refusal> {
    let (months, days, micros) = match value {
        Constant::Interval(span) => (
            span.months.to_string(),
            span.days.to_string(),
            span.micros.to_string(),
        ),
        Constant::Null => ("NULL".into(), "NULL".into(), "NULL".into()),
        _ => return Err(unsupported("interval")),
    };
    Ok(format!(
        "CAST(tuple({months}, {days}, {micros}) AS {CLICKHOUSE_INTERVAL_TUPLE})"
    ))
}

/// Whether ClickHouse's Date32 holds the day `day` days after 1970-01-01.
fn held(day: i64) -> bool {
    (CLICKHOUSE_FIRST_DAY..=CLICKHOUSE_LAST_DAY).contains(&day)
}

/// Whether `start` plus `span`, months first, then days, then microseconds as DuckDB adds them, stays in the Date32 range throughout.
fn shift_held(start: i64, span: Span) -> Option<bool> {
    let clock = start.rem_euclid(MICROS_PER_DAY);
    let (year, month, day) = civil_from_days(start.div_euclid(MICROS_PER_DAY));
    let total = (year * MONTHS_PER_YEAR + month - 1).checked_add(span.months)?;
    let (Ok(year), Ok(month), Ok(day)) = (
        i32::try_from(total.div_euclid(MONTHS_PER_YEAR)),
        u32::try_from(total.rem_euclid(MONTHS_PER_YEAR) + 1),
        u32::try_from(day),
    ) else {
        return None;
    };
    let day = day.min(days_in_month(year, month));
    let first = i64::from(days_from_civil(year, month, day));
    let second = first.checked_add(span.days)?;
    let end = second
        .checked_mul(MICROS_PER_DAY)?
        .checked_add(clock)?
        .checked_add(span.micros)?;
    Some(held(first) && held(second) && held(end.div_euclid(MICROS_PER_DAY)))
}

/// A date, timestamp or UTC TIMESTAMPTZ `stamp` plus or minus an interval whose months, days and microseconds read as `parts`, refused unless every input stays in range.
pub(crate) fn shifted(
    stamp: &str,
    parts: [String; 3],
    pairs: &[(Constant, Constant)],
    subtract: bool,
) -> Result<(String, DuckdbType), Refusal> {
    for pair in pairs {
        let (Constant::Temporal(text), Constant::Interval(span)) = pair else {
            continue;
        };
        let start = match temporal_text(text) {
            Ok(naive) => naive_instant(naive),
            Err(_) => naive_instant(&utc_text(text)?),
        }
        .ok_or_else(|| unsupported("timestamp"))?;
        let span = if subtract {
            Span {
                months: span
                    .months
                    .checked_neg()
                    .ok_or_else(|| unsupported("interval"))?,
                days: span
                    .days
                    .checked_neg()
                    .ok_or_else(|| unsupported("interval"))?,
                micros: span
                    .micros
                    .checked_neg()
                    .ok_or_else(|| unsupported("interval"))?,
            }
        } else {
            *span
        };
        if shift_held(start, span) != Some(true) {
            return Err(unsupported("calendar range"));
        }
    }
    let [months, days, micros] = parts.map(|p| if subtract { format!("-({p})") } else { p });
    Ok((
        format!("addMicroseconds(addDays(addMonths({stamp}, {months}), {days}), {micros})"),
        DuckdbType::Timestamp,
    ))
}

/// DuckDB's date_part of an interval whose months, days and microseconds read as `parts`: each field truncated toward zero, and epoch counting a year as 365.25 days and a month as 30.
pub(crate) fn interval_part(
    part: &str,
    parts: &[String; 3],
) -> Result<(String, DuckdbType), Refusal> {
    let [months, days, micros] = parts;
    let field = match part.to_ascii_lowercase().as_str() {
        "year" | "years" => format!("intDiv({months}, {MONTHS_PER_YEAR})"),
        "month" | "months" => format!("{months} % {MONTHS_PER_YEAR}"),
        "day" | "days" => days.clone(),
        "hour" | "hours" => format!("intDiv({micros}, {MICROS_PER_HOUR})"),
        "minute" | "minutes" => {
            format!("intDiv({micros} % {MICROS_PER_HOUR}, {MICROS_PER_MINUTE})")
        }
        "second" | "seconds" => {
            format!("intDiv({micros} % {MICROS_PER_MINUTE}, {MICROS_PER_SECOND})")
        }
        "millisecond" | "milliseconds" => {
            format!("intDiv({micros} % {MICROS_PER_MINUTE}, {MICROS_PER_MILLISECOND})")
        }
        "microsecond" | "microseconds" => format!("{micros} % {MICROS_PER_MINUTE}"),
        "epoch" => {
            return Ok((
                format!(
                    "toFloat64(intDiv({months}, {MONTHS_PER_YEAR}) * {SECONDS_PER_YEAR} \
                     + {months} % {MONTHS_PER_YEAR} * {SECONDS_PER_MONTH} + {days} * {SECONDS_PER_DAY}) \
                     + {micros} / {MICROS_PER_SECOND}"
                ),
                DuckdbType::Double,
            ));
        }
        _ => return Err(unsupported("interval part")),
    };
    Ok((format!("toInt64({field})"), DuckdbType::BIGINT))
}

/// Day of year counts from January 1 because toDayOfYear reports 364 on the last Date32 day, 2299-12-31.
pub(crate) fn extract(
    part: &str,
    sql: &str,
    ty: DuckdbType,
) -> Result<(String, DuckdbType), Refusal> {
    if !matches!(
        ty,
        DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz
    ) {
        return Err(unsupported("extract"));
    }
    let func = match part.to_ascii_lowercase().as_str() {
        "year" => "toYear",
        "quarter" => "toQuarter",
        "month" => "toMonth",
        "day" | "dayofmonth" => "toDayOfMonth",
        "dayofyear" | "doy" => {
            let first = format!("toDate32(concat(toString(toYear({sql})), '-01-01'))");
            return Ok((
                format!("dateDiff('day', {first}, {sql}) + 1"),
                DuckdbType::BIGINT,
            ));
        }
        "isodow" => "toDayOfWeek",
        "week" | "weekofyear" => "toISOWeek",
        "isoyear" => "toISOYear",
        "dayofweek" | "dow" | "weekday" => {
            return Ok((
                format!("toInt64(toDayOfWeek({sql}) % 7)"),
                DuckdbType::BIGINT,
            ));
        }
        "hour" if ty != DuckdbType::Date => "toHour",
        "minute" if ty != DuckdbType::Date => "toMinute",
        "second" if ty != DuckdbType::Date => "toSecond",
        "hour" | "minute" | "second" | "millisecond" | "microsecond" if ty == DuckdbType::Date => {
            return Ok((format!("toInt64(toYear({sql}) * 0)"), DuckdbType::BIGINT));
        }
        _ => {
            return calendar_part(part, sql, ty);
        }
    };
    Ok((format!("toInt64({func}({sql}))"), DuckdbType::BIGINT))
}

/// `x AT TIME ZONE 'UTC'`: a TIMESTAMPTZ's wall-clock time in UTC and a TIMESTAMP read as UTC. Any other zone is refused: DuckDB's and ClickHouse's zone data differ for many zones before 1971 and after 2026, ClickHouse takes zone names only in their exact case, and a wall-clock time a clock change skips or repeats names no single instant.
pub(crate) fn at_time_zone(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let at = understood(payload, "at_time_zone", &["this", "zone"])?;
    let Some(Constant::Text(zone)) = literal(field(at, "zone"), log)?.constant else {
        return Err(unsupported("time zone"));
    };
    if !zone.eq_ignore_ascii_case("UTC") {
        return Err(unsupported("time zone"));
    }
    let (x, ty) = scalar(field(at, "this"), input, log)?;
    let ty = match ty {
        DuckdbType::TimestampTz => DuckdbType::Timestamp,
        DuckdbType::Timestamp => DuckdbType::TimestampTz,
        _ => return Err(unsupported("time zone")),
    };
    Ok((typed(&x, ty)?, ty))
}

/// DuckDB's INTERVAL plus or minus INTERVAL, field by field, raising as DuckDB does when months or days leave 32 bits or microseconds leave 64.
pub(crate) fn interval_sum(
    left: [String; 3],
    right: [String; 3],
    subtract: bool,
) -> (String, DuckdbType) {
    let sign = if subtract { '-' } else { '+' };
    let [months, days, micros] = left;
    let [months2, days2, micros2] = right;
    (
        format!(
            "CAST(tuple(accurateCast({months} {sign} {months2}, 'Nullable(Int32)'), \
             accurateCast({days} {sign} {days2}, 'Nullable(Int32)'), \
             accurateCast(toInt128({micros}) {sign} {micros2}, 'Nullable(Int64)')) \
             AS {CLICKHOUSE_INTERVAL_TUPLE})"
        ),
        DuckdbType::Interval,
    )
}

/// DuckDB's time_bucket(width, stamp) over a DATE, TIMESTAMP or TIMESTAMPTZ stamp, checked row by row where both are known.
pub(crate) fn bucketed(
    width: &Value,
    stamp: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let (sql, ty) = scalar(stamp, input, log)?;
    if !matches!(
        ty,
        DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz
    ) {
        return Err(unsupported("time_bucket"));
    }
    let pairs: Vec<(Constant, Constant)> = input
        .values(width, log)?
        .into_iter()
        .zip(input.values(stamp, log)?)
        .collect();
    time_bucket(interval_operand(width, input, log)?, (&sql, ty), &pairs)
}

/// DuckDB's time_bucket(width, stamp) without an origin: month widths count from 2000-01-01 and day and time widths from Monday 2000-01-03, raising where DuckDB does on a width that is not positive or mixes months with days or time, or, for a TIMESTAMPTZ, days with time. A NULL width is NULL, where ClickHouse's greatest would skip it and keep the stamp. Refused unless every row's bucket stays inside Date32.
fn time_bucket(
    width: [String; 3],
    (stamp, ty): (&str, DuckdbType),
    pairs: &[(Constant, Constant)],
) -> Result<(String, DuckdbType), Refusal> {
    for pair in pairs {
        let (Constant::Interval(span), Constant::Temporal(text)) = pair else {
            continue;
        };
        let start = match temporal_text(text) {
            Ok(naive) => naive_instant(naive),
            Err(_) => naive_instant(&utc_text(text)?),
        }
        .ok_or_else(|| unsupported("timestamp"))?;
        if bucket_held(*span, start) == Some(false) {
            return Err(unsupported("calendar range"));
        }
    }
    let [months, days, micros] = width;
    let s = typed(stamp, DuckdbType::Timestamp)?;
    let origin_month = BUCKET_ORIGIN_YEAR * MONTHS_PER_YEAR;
    let origin = BUCKET_ORIGIN_DAY * MICROS_PER_DAY;
    let offset = format!("(toYear({s}) * {MONTHS_PER_YEAR} + toMonth({s}) - 1 - {origin_month})");
    let month =
        format!("({origin_month} + {offset} - positiveModulo({offset}, greatest({months}, 1)))");
    let by_month = format!(
        "toDateTime64(makeDate32(intDiv({month}, {MONTHS_PER_YEAR}), {month} % {MONTHS_PER_YEAR} + 1, 1), 6)"
    );
    let span = format!("(toInt128({days}) * {MICROS_PER_DAY} + {micros})");
    let since = format!("(toUnixTimestamp64Micro({s}) - {origin})");
    let by_time = format!(
        "fromUnixTimestamp64Micro(toInt64({origin} + {since} - positiveModulo({since}, greatest({span}, 1))))"
    );
    let mixed = if ty == DuckdbType::TimestampTz {
        format!(" OR ({days} != 0 AND {micros} != 0)")
    } else {
        String::new()
    };
    let invalid = format!(
        "ifNull(isNotNull({s}) AND ({months} < 0 OR ({months} != 0 AND ({days} != 0 OR {micros} != 0)) \
         OR ({months} = 0 AND {span} <= 0){mixed}), 0)"
    );
    let bucket = format!(
        "if(isNull({months}), NULL, addMicroseconds(if({months} != 0, {by_month}, {by_time}), \
         throwIf({invalid}, 'time_bucket width')))"
    );
    Ok((typed(&bucket, ty)?, ty))
}

/// Whether DuckDB's bucket of `start` by the width `span` stays inside Date32, a bucket past 64-bit days being outside it; `None` where DuckDB raises.
fn bucket_held(span: Span, start: i64) -> Option<bool> {
    if span.months > 0 && span.days == 0 && span.micros == 0 {
        let (year, month, _) = civil_from_days(start.div_euclid(MICROS_PER_DAY));
        let offset = year * MONTHS_PER_YEAR + month - 1 - BUCKET_ORIGIN_YEAR * MONTHS_PER_YEAR;
        let bucket = BUCKET_ORIGIN_YEAR * MONTHS_PER_YEAR + offset - offset.rem_euclid(span.months);
        return Some(
            match (
                i32::try_from(bucket.div_euclid(MONTHS_PER_YEAR)),
                u32::try_from(bucket.rem_euclid(MONTHS_PER_YEAR) + 1),
            ) {
                (Ok(year), Ok(month)) => held(i64::from(days_from_civil(year, month, 1))),
                _ => false,
            },
        );
    }
    let width = i128::from(span.days) * i128::from(MICROS_PER_DAY) + i128::from(span.micros);
    if span.months != 0 || width <= 0 {
        return None;
    }
    let origin = i128::from(BUCKET_ORIGIN_DAY * MICROS_PER_DAY);
    let since = i128::from(start) - origin;
    let bucket = origin + since - since.rem_euclid(width);
    Some(
        match i64::try_from(bucket.div_euclid(i128::from(MICROS_PER_DAY))) {
            Ok(day) => held(day),
            Err(_) => false,
        },
    )
}

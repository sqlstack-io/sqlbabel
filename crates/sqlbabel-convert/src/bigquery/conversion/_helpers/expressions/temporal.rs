//! Date, datetime, time, timestamp, interval and range literals, each written as DuckDB's literal of the same value.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{expression, is_null};
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::support::guards::quoted_text;
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{field, refused, understood};
use crate::bigquery::conversion::constants::{
    DAY_LIMIT, DAY_PART, DAYS_PER_WEEK, FEBRUARY, HOUR_PART, INTERVAL_ERROR, MAX_DAY, MAX_HOUR,
    MAX_MINUTE, MAX_MONTH, MAX_YEAR, MICRO_DIGITS, MICROS_LIMIT, MICROS_PER_HOUR, MICROS_PER_MILLI,
    MICROS_PER_MINUTE, MICROS_PER_SECOND, MONTH_LIMIT, MONTHS_PER_QUARTER, MONTHS_PER_YEAR,
    NANO_DIGITS, SECOND_PART, UNBOUNDED,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// A `DATE`, `DATETIME`, `TIME` or `TIMESTAMP` literal's text, as DuckDB's literal of the same value.
pub(crate) fn temporal_literal(kind: &str, text: &str) -> Result<Emitted, Refusal> {
    let canonical = match kind {
        "date" => civil_date(text).map(|value| (BigqueryType::Date, value)),
        "datetime" => civil_datetime(text).map(|value| (BigqueryType::Datetime, value)),
        "time" => clock(text).map(|value| (BigqueryType::Time, value)),
        _ => instant(text).map(|value| (BigqueryType::Timestamp, value)),
    };
    let (data_type, canonical) = canonical.ok_or_else(|| {
        refused(
            "literal",
            format!(
                "`{text}` is not a {} literal BigQuery reads",
                kind.to_uppercase()
            ),
        )
    })?;
    Ok(temporal(data_type, canonical))
}

/// A known date or time of `data_type` in its canonical text.
pub(crate) fn temporal(data_type: BigqueryType, canonical: String) -> Emitted {
    Emitted {
        sql: format!("{} {}", data_type.duckdb_name(), quoted_text(&canonical)),
        data_type,
        constant: Some(Constant::Temporal(canonical)),
    }
}

/// `YYYY-[M]M-[D]D` as `YYYY-MM-DD`, a day of years 1 to 9999.
fn civil_date(text: &str) -> Option<String> {
    let [year, month, day] = text.split('-').collect::<Vec<_>>()[..] else {
        return None;
    };
    let (year, month, day) = (digits(year, 4)?, digits(month, 2)?, digits(day, 2)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => MAX_DAY,
    };
    ((1..=MAX_YEAR).contains(&year)
        && (1..=MAX_MONTH).contains(&month)
        && (1..=last).contains(&day))
    .then(|| format!("{year:04}-{month:02}-{day:02}"))
}

/// A date, then optionally a space or `T` and a time of day, as `YYYY-MM-DD HH:MM:SS[.f]`.
fn civil_datetime(text: &str) -> Option<String> {
    match text.split_once([' ', 'T', 't']) {
        Some((date, time)) => Some(format!("{} {}", civil_date(date)?, clock(time)?)),
        None => Some(format!("{} 00:00:00", civil_date(text)?)),
    }
}

/// `[H]H:[M]M:[S]S[.f]` with at most six digits of a second, as `HH:MM:SS[.f]`.
fn clock(text: &str) -> Option<String> {
    let [hour, minute, second] = text.split(':').collect::<Vec<_>>()[..] else {
        return None;
    };
    let (second, fraction) = second.split_once('.').unwrap_or((second, ""));
    let (hour, minute, second) = (digits(hour, 2)?, digits(minute, 2)?, digits(second, 2)?);
    let fraction_ok =
        fraction.len() <= MICRO_DIGITS && fraction.bytes().all(|b| b.is_ascii_digit());
    (hour <= MAX_HOUR && minute <= MAX_MINUTE && second <= MAX_MINUTE && fraction_ok).then(|| {
        match fraction.is_empty() {
            true => format!("{hour:02}:{minute:02}:{second:02}"),
            false => format!("{hour:02}:{minute:02}:{second:02}.{fraction}"),
        }
    })
}

/// A datetime and a zone, `Z`, `UTC`, an offset or a zone name, read in UTC when it has none.
fn instant(text: &str) -> Option<String> {
    let (date, rest) = text.split_once([' ', 'T', 't']).unwrap_or((text, ""));
    let time_end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == ':' || c == '.'))
        .unwrap_or(rest.len());
    let (time, zone) = rest.split_at(time_end);
    let datetime = match time.is_empty() {
        true => format!("{} 00:00:00", civil_date(date)?),
        false => format!("{} {}", civil_date(date)?, clock(time)?),
    };
    let zone = zone.strip_prefix(' ').unwrap_or(zone);
    let zone = match zone {
        "" | "Z" | "z" | "UTC" => "+00:00".to_owned(),
        _ if zone.starts_with(['+', '-']) => offset(zone)?,
        _ if !time.is_empty() && named_zone(zone) => format!(" {zone}"),
        _ => return None,
    };
    Some(format!("{datetime}{zone}"))
}

/// `+H`, `+HH` or `+HH:MM`, either sign, as `+HH:MM`.
fn offset(text: &str) -> Option<String> {
    let (sign, rest) = text.split_at(1);
    let (hours, minutes) = rest.split_once(':').unwrap_or((rest, "0"));
    let (hours, minutes) = (digits(hours, 2)?, digits(minutes, 2)?);
    (hours <= MAX_HOUR && minutes <= MAX_MINUTE).then(|| format!("{sign}{hours:02}:{minutes:02}"))
}

/// An IANA zone name such as `America/Los_Angeles`, which DuckDB's ICU and BigQuery both read from the zone database.
fn named_zone(text: &str) -> bool {
    text.contains('/') && text.split('/').all(zone_part)
}

/// One `/`-separated part of a zone name: letters, digits, `_`, `+` and `-`.
fn zone_part(part: &str) -> bool {
    !part.is_empty() && part.chars().all(zone_character)
}

fn zone_character(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_+-".contains(c)
}

/// A non-empty run of decimal digits as a number; `None` for any other text or one too large.
fn decimal(text: &str) -> Option<i64> {
    match text.is_empty() {
        true => None,
        false => text.bytes().try_fold(0_i64, |total, byte| {
            byte.is_ascii_digit()
                .then(|| total.checked_mul(10)?.checked_add(i64::from(byte - b'0')))
                .flatten()
        }),
    }
}

/// Microseconds since 1970-01-01 in UTC of a timestamp's canonical text with an offset; `None` in a named zone.
fn utc_micros(canonical: &str) -> Option<i128> {
    let (local, zone) = canonical.split_at(canonical.len().checked_sub(6)?);
    let sign: i64 = match zone.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let (date, time) = local.split_once(' ')?;
    let [year, month, day] = date.split('-').map(decimal).collect::<Option<Vec<_>>>()?[..] else {
        return None;
    };
    let (whole, fraction) = time.split_once('.').unwrap_or((time, ""));
    let [hour, minute, second] = whole.split(':').map(decimal).collect::<Option<Vec<_>>>()?[..]
    else {
        return None;
    };
    let micros = decimal(&format!("{fraction:0<MICRO_DIGITS$}"))?;
    let shifted = if month <= FEBRUARY { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let year_of_era = shifted - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let offset = decimal(&zone[1..3])? * 60 + decimal(&zone[4..6])?;
    let minutes = days * 1440 + hour * 60 + minute - sign * offset;
    Some(i128::from(
        (minutes * 60 + second) * MICROS_PER_SECOND + micros,
    ))
}

/// One to `width` decimal digits as a number.
fn digits(text: &str, width: usize) -> Option<i64> {
    match text.len() <= width {
        true => decimal(text),
        false => None,
    }
}

/// `INTERVAL n part` or `INTERVAL 'text' part TO part`, its months, days and microseconds kept apart.
pub(crate) fn interval(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "interval", &["this", "unit"])?;
    let unit = field(node, "unit");
    let text = |name: &str| unit.get(name).and_then(Value::as_str).unwrap_or_default();
    match text("type") {
        "simple" => single_part(expression(field(node, "this"), site)?, text("unit")),
        "span" => match expression(field(node, "this"), site)?.constant {
            Some(Constant::Text(value)) => spanned(&value, text("this"), text("expression")),
            _ => Err(refused(
                "interval",
                "an interval over a range of parts reads a string literal".to_owned(),
            )),
        },
        other => Err(refused(
            "interval",
            format!("no rule reads an interval unit of kind `{other}`"),
        )),
    }
}

/// `INTERVAL n part`: folded when `n` is known, else DuckDB's `to_` function behind BigQuery's range check.
fn single_part(value: Emitted, part: &str) -> Result<Emitted, Refusal> {
    let (scale, field_limit, function) = match part {
        "Year" => (
            Scale::Months(MONTHS_PER_YEAR),
            MONTH_LIMIT / MONTHS_PER_YEAR,
            "to_years",
        ),
        "Quarter" => (
            Scale::Months(MONTHS_PER_QUARTER),
            MONTH_LIMIT / MONTHS_PER_QUARTER,
            "to_quarters",
        ),
        "Month" => (Scale::Months(1), MONTH_LIMIT, "to_months"),
        "Week" => (
            Scale::Days(DAYS_PER_WEEK),
            DAY_LIMIT / DAYS_PER_WEEK,
            "to_weeks",
        ),
        "Day" => (Scale::Days(1), DAY_LIMIT, "to_days"),
        "Hour" => (
            Scale::Micros(MICROS_PER_HOUR),
            MICROS_LIMIT / MICROS_PER_HOUR,
            "to_hours",
        ),
        "Minute" => (
            Scale::Micros(MICROS_PER_MINUTE),
            MICROS_LIMIT / MICROS_PER_MINUTE,
            "to_minutes",
        ),
        "Second" => (
            Scale::Micros(MICROS_PER_SECOND),
            MICROS_LIMIT / MICROS_PER_SECOND,
            "to_seconds",
        ),
        "Millisecond" => (
            Scale::Micros(MICROS_PER_MILLI),
            MICROS_LIMIT / MICROS_PER_MILLI,
            "to_milliseconds",
        ),
        "Microsecond" => (Scale::Micros(1), MICROS_LIMIT, "to_microseconds"),
        other => {
            return Err(refused(
                "interval",
                format!("no rule reads an interval of the part `{other}`"),
            ));
        }
    };
    if is_null(&value) {
        return Ok(null_of(BigqueryType::Interval));
    }
    if value.data_type != BigqueryType::Int64 {
        return Err(refused(
            "interval",
            format!(
                "an interval counts an INT64, not {}",
                value.data_type.name()
            ),
        ));
    }
    match value.constant {
        Some(Constant::Int(count)) if count.unsigned_abs() <= field_limit.unsigned_abs() => {
            let field = |unit: i64| count * unit;
            Ok(match scale {
                Scale::Months(unit) => interval_value(field(unit), 0, 0),
                Scale::Days(unit) => interval_value(0, field(unit), 0),
                Scale::Micros(unit) => interval_value(0, 0, field(unit)),
            })
        }
        Some(_) => Err(refused(
            "interval",
            format!("BigQuery rejects an interval of more than {field_limit} {part}s"),
        )),
        None => Ok(Emitted {
            sql: format!(
                "if(abs({x}) <= {field_limit}, {function}({x}), error('{INTERVAL_ERROR}'))",
                x = value.sql
            ),
            data_type: BigqueryType::Interval,
            constant: None,
        }),
    }
}

/// The field an interval part counts, and how many of that field one of the part is.
#[derive(Clone, Copy)]
enum Scale {
    Months(i64),
    Days(i64),
    Micros(i64),
}

/// `'Y-M D H:M:S.f'` read as the parts `from` to `to` name, each section with its own sign.
fn spanned(text: &str, from: &str, to: &str) -> Result<Emitted, Refusal> {
    const PARTS: [&str; 6] = ["Year", "Month", "Day", "Hour", "Minute", "Second"];
    let wrong = || {
        refused(
            "interval",
            format!("`{text}` is not an interval of {from} to {to} BigQuery reads"),
        )
    };
    let (Some(first), Some(last)) = (
        PARTS.iter().position(|p| *p == from),
        PARTS.iter().position(|p| *p == to),
    ) else {
        return Err(wrong());
    };
    if first >= last {
        return Err(wrong());
    }
    let mut sections = text.split(' ');
    let mut take = || sections.next().ok_or_else(wrong);
    let (mut months, mut days, mut micros) = (0_i64, 0_i64, 0_i64);
    if first <= 1 {
        let (negative, section) = signed(take()?);
        let values = section
            .split('-')
            .map(|v| digits(v, NANO_DIGITS))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(wrong)?;
        months = match (first, last.min(1), values.as_slice()) {
            (0, 1, [years, months]) => years * MONTHS_PER_YEAR + months,
            (0, 0, [years]) => years * MONTHS_PER_YEAR,
            (1, 1, [months]) => *months,
            _ => return Err(wrong()),
        };
        months = if negative { -months } else { months };
    }
    if first <= DAY_PART && last >= DAY_PART {
        let (negative, section) = signed(take()?);
        let count = digits(section, NANO_DIGITS).ok_or_else(wrong)?;
        days = if negative { -count } else { count };
    }
    if last >= HOUR_PART {
        let (negative, section) = signed(take()?);
        let (whole, fraction) = section.split_once('.').unwrap_or((section, ""));
        let units = [MICROS_PER_HOUR, MICROS_PER_MINUTE, MICROS_PER_SECOND];
        let start = first.max(HOUR_PART) - HOUR_PART;
        let values: Vec<&str> = whole.split(':').collect();
        if values.len() != last - HOUR_PART - start + 1
            || (!fraction.is_empty() && last != SECOND_PART)
        {
            return Err(wrong());
        }
        for (value, unit) in values.iter().zip(&units[start..]) {
            micros += digits(value, NANO_DIGITS).ok_or_else(wrong)? * unit;
        }
        micros += fraction_micros(fraction).ok_or_else(|| {
            refused(
                "interval",
                format!("`{text}` has a part below a microsecond, which no DuckDB interval holds"),
            )
        })?;
        micros = if negative { -micros } else { micros };
    }
    if sections.next().is_some()
        || months.abs() > MONTH_LIMIT
        || days.abs() > DAY_LIMIT
        || micros.abs() > MICROS_LIMIT
    {
        return Err(wrong());
    }
    Ok(interval_value(months, days, micros))
}

/// Up to nine digits of a second as microseconds, `None` when a digit past the sixth is not zero.
fn fraction_micros(fraction: &str) -> Option<i64> {
    if fraction.len() > NANO_DIGITS || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (micro, nano) = fraction.split_at(fraction.len().min(MICRO_DIGITS));
    match nano.bytes().all(|b| b == b'0') {
        true => decimal(&format!("{micro:0<MICRO_DIGITS$}")),
        false => None,
    }
}

fn signed(text: &str) -> (bool, &str) {
    text.strip_prefix('-')
        .map_or((false, text), |rest| (true, rest))
}

/// A known interval as DuckDB's literal, such as `INTERVAL '14 months -3 days 04:05:06.789'`.
pub(crate) fn interval_value(months: i64, days: i64, micros: i64) -> Emitted {
    let mut parts: Vec<String> = Vec::new();
    if months != 0 {
        parts.push(format!("{months} months"));
    }
    if days != 0 {
        parts.push(format!("{days} days"));
    }
    if micros != 0 || parts.is_empty() {
        let sign = if micros < 0 { "-" } else { "" };
        let magnitude = micros.unsigned_abs();
        let seconds = magnitude / MICROS_PER_SECOND.unsigned_abs();
        let fraction = magnitude % MICROS_PER_SECOND.unsigned_abs();
        let minutes_per_hour = (MICROS_PER_HOUR / MICROS_PER_MINUTE).unsigned_abs();
        let clock = format!(
            "{sign}{:02}:{:02}:{:02}",
            seconds / (minutes_per_hour * minutes_per_hour),
            seconds / minutes_per_hour % minutes_per_hour,
            seconds % minutes_per_hour
        );
        parts.push(match fraction {
            0 => clock,
            _ => format!("{clock}.{fraction:06}")
                .trim_end_matches('0')
                .to_owned(),
        });
    }
    Emitted {
        sql: format!("INTERVAL {}", quoted_text(&parts.join(" "))),
        data_type: BigqueryType::Interval,
        constant: Some(Constant::Interval {
            months,
            days,
            micros,
        }),
    }
}

/// `'[lo, hi)'` cast to a range of `element`, as a DuckDB struct of its bounds, an `UNBOUNDED` bound NULL.
pub(crate) fn range_literal(text: &str, data_type: BigqueryType) -> Result<Emitted, Refusal> {
    let element = data_type
        .range_element()
        .ok_or_else(|| refused("cast", "not a range type".to_owned()))?;
    let wrong = || {
        refused(
            "cast",
            format!("`{text}` is not a {} BigQuery reads", data_type.name()),
        )
    };
    let inner = text
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(')'))
        .ok_or_else(wrong)?;
    let (lo, hi) = inner.split_once(',').ok_or_else(wrong)?;
    let bound = |part: &str| -> Result<Option<String>, Refusal> {
        let part = part.trim_matches(' ');
        if part.eq_ignore_ascii_case(UNBOUNDED) || part.eq_ignore_ascii_case("NULL") {
            return Ok(None);
        }
        let kind = match element {
            BigqueryType::Date => "date",
            BigqueryType::Datetime => "datetime",
            _ => "timestamp",
        };
        match temporal_literal(kind, part)?.constant {
            Some(Constant::Temporal(value)) => Ok(Some(value)),
            _ => Err(wrong()),
        }
    };
    let (lo, hi) = (bound(lo)?, bound(hi)?);
    if let (Some(start), Some(end)) = (&lo, &hi) {
        let ordered = match element {
            BigqueryType::Timestamp => utc_micros(start).zip(utc_micros(end)).map(|(a, b)| a < b),
            _ => Some(start < end),
        };
        match ordered {
            Some(true) => {}
            Some(false) => {
                return Err(refused(
                    "cast",
                    format!("BigQuery rejects `{text}`: its start is not before its end"),
                ));
            }
            None => {
                return Err(refused(
                    "cast",
                    format!("no rule orders the bounds of `{text}`, written in a named zone"),
                ));
            }
        }
    }
    let write = |value: &Option<String>| match value {
        Some(value) => temporal(element, value.clone()).sql,
        None => format!("CAST(NULL AS {})", element.duckdb_name()),
    };
    Ok(Emitted {
        sql: format!("{{'lo': {}, 'hi': {}}}", write(&lo), write(&hi)),
        data_type,
        constant: Some(Constant::Range(lo, hi)),
    })
}

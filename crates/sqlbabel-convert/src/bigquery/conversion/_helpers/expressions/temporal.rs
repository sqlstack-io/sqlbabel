//! Date, datetime, time, timestamp, interval and range literals, each written as DuckDB's literal of the same value.

use serde_json::Value;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{expression, is_null};
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::support::guards::{guarded, quoted_text};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{field, refused, understood};
use crate::bigquery::conversion::_helpers::support::zones::{
    known_zone, offset_minutes, region_name, relies_on_zone_rules, zoned_instant,
};
use crate::bigquery::conversion::constants::{
    DAY_LIMIT, DAY_PART, DAYS_PER_WEEK, FEBRUARY, HOUR_PART, INTEGER_OVERFLOW_ERROR,
    INTERVAL_ERROR, MAX_DAY, MAX_HOUR, MAX_MINUTE, MAX_MONTH, MAX_YEAR, MICRO_DIGITS, MICROS_LIMIT,
    MICROS_PER_HOUR, MICROS_PER_MILLI, MICROS_PER_MINUTE, MICROS_PER_SECOND, MONTH_LIMIT,
    MONTHS_PER_QUARTER, MONTHS_PER_YEAR, NANO_DIGITS, SECOND_PART, UNBOUNDED,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// Minutes in an hour, for an offset written as hours and minutes.
const MINUTES_PER_HOUR: i64 = 60;
/// BigQuery's first and last TIMESTAMP in microseconds since 1970-01-01 UTC, and the first and last days of its range.
const MIN_TIMESTAMP_MICROS: i128 = -62_135_596_800_000_000;
const MAX_TIMESTAMP_MICROS: i128 = 253_402_300_799_999_999;
const FIRST_DAY: &str = "0001-01-01";
const LAST_DAY: &str = "9999-12-31";
const YEAR_DIGITS: usize = 4;

/// A `DATE`, `DATETIME`, `TIME` or `TIMESTAMP` literal's text, as DuckDB's literal of the same value; one naming a region relies on `zone_rules` at `at`.
pub(crate) fn temporal_literal(
    kind: &str,
    text: &str,
    at: (&ProvenanceLog, &str),
) -> Result<Emitted, Refusal> {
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
                "`{text}` is not a {} literal SQLBabel reads as BigQuery does",
                kind.to_uppercase()
            ),
        )
    })?;
    match (data_type, canonical.rsplit_once(' ')) {
        (BigqueryType::Timestamp, Some((local, name))) if local.contains(' ') => {
            if region_name(name) {
                relies_on_zone_rules(at);
            }
            Ok(Emitted {
                sql: zoned_instant(
                    &quoted_text(name),
                    &format!("TIMESTAMP {}", quoted_text(local)),
                ),
                data_type,
                constant: None,
            })
        }
        _ => Ok(temporal(data_type, canonical)),
    }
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
    if year.len() != YEAR_DIGITS {
        return None;
    }
    let (year, month, day) = (
        digits(year, YEAR_DIGITS)?,
        digits(month, 2)?,
        digits(day, 2)?,
    );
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
    let (second, fraction) = match second.split_once('.') {
        Some((_, "")) => return None,
        Some(parts) => parts,
        None => (second, ""),
    };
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

/// A datetime and its zone as BigQuery spells them: `Z` or an offset right after the time, or a space and `UTC`, `UTC` and an offset, or a zone name; read in UTC with none.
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
    let spelled = match (time.is_empty(), zone, zone.strip_prefix(' ')) {
        (_, "", _) | (false, "Z" | "z", _) | (false, _, Some("UTC")) => Some(0),
        (false, _, None) if zone.starts_with(['+', '-']) => offset_minutes(zone),
        (false, _, Some(spaced)) if spaced.starts_with("UTC") => offset_minutes(spaced),
        (false, _, Some(name)) if known_zone(name) => {
            return in_years(&datetime).then(|| format!("{datetime} {name}"));
        }
        _ => None,
    }?;
    let (sign, minutes) = match spelled < 0 {
        true => ('-', -spelled),
        false => ('+', spelled),
    };
    let canonical = format!(
        "{datetime}{sign}{:02}:{:02}",
        minutes / MINUTES_PER_HOUR,
        minutes % MINUTES_PER_HOUR
    );
    let micros = utc_micros(&canonical)?;
    (MIN_TIMESTAMP_MICROS..=MAX_TIMESTAMP_MICROS)
        .contains(&micros)
        .then_some(canonical)
}

/// Whether a wall-clock datetime falls inside BigQuery's range in every zone: not on its first or last day.
fn in_years(datetime: &str) -> bool {
    !(datetime.starts_with(FIRST_DAY) || datetime.starts_with(LAST_DAY))
}

/// A non-empty run of decimal digits as a number; `None` for any other text or one too large.
pub(crate) fn decimal(text: &str) -> Option<i64> {
    match text.is_empty() {
        true => None,
        false => text.bytes().try_fold(0_i64, |total, byte| {
            byte.is_ascii_digit()
                .then(|| total.checked_mul(10)?.checked_add(i64::from(byte - b'0')))
                .flatten()
        }),
    }
}

/// The instant a range bound's canonical text names, in microseconds, so bounds compare by value: a DATETIME's `00:00:00` and `00:00:00.0` are one instant, though their texts differ. `None` for a timestamp in a named zone.
pub(crate) fn bound_micros(element: BigqueryType, canonical: &str) -> Option<i128> {
    match element {
        BigqueryType::Timestamp => utc_micros(canonical),
        BigqueryType::Datetime => utc_micros(&format!("{canonical}+00:00")),
        _ => utc_micros(&format!("{canonical} 00:00:00+00:00")),
    }
}

/// Microseconds since 1970-01-01 in UTC of a timestamp's canonical text with an offset; `None` in a named zone.
pub(crate) fn utc_micros(canonical: &str) -> Option<i128> {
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
        None => {
            let multiplied = match scale {
                Scale::Months(unit) | Scale::Days(unit) if unit > 1 => Some(vec![format!(
                    "NOT ({} BETWEEN {} AND {})",
                    value.sql,
                    i64::MIN / unit,
                    i64::MAX / unit
                )]),
                _ => None,
            };
            Ok(guarded(
                vec![
                    (multiplied, INTEGER_OVERFLOW_ERROR),
                    (
                        Some(vec![format!(
                            "NOT ({} BETWEEN -{field_limit} AND {field_limit})",
                            value.sql
                        )]),
                        INTERVAL_ERROR,
                    ),
                ],
                format!("{function}({})", value.sql),
                BigqueryType::Interval,
                false,
            ))
        }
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

/// A refusal of a range literal, keyed as the cast to RANGE it reads as, so it names the range type's form and not every cast's.
fn range_refused(reason: String) -> Refusal {
    missing(
        Construct::new(ConstructFamily::Cast, BigqueryType::RangeDate.cast_key()),
        reason,
    )
}

/// `'[lo, hi)'` as a struct of its bounds. SAFE_CAST returns a NULL struct for invalid spacing or reversed or equal bounds, distinct from two unbounded fields.
pub(crate) fn range_literal(
    text: &str,
    data_type: BigqueryType,
    safe: bool,
    at: (&ProvenanceLog, &str),
) -> Result<Emitted, Refusal> {
    let element = data_type
        .range_element()
        .ok_or_else(|| range_refused("not a range type".to_owned()))?;
    let wrong = || {
        range_refused(format!(
            "`{text}` is not a {} BigQuery reads",
            data_type.name()
        ))
    };
    let inner = text
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(')'))
        .ok_or_else(wrong)?;
    let Some((lo, hi)) = inner
        .split_once(", ")
        .filter(|(lo, hi)| lo.trim_matches(' ') == *lo && hi.trim_matches(' ') == *hi)
    else {
        return if safe {
            Ok(null_of(data_type))
        } else {
            Err(wrong())
        };
    };
    let bound = |part: &str| -> Result<Option<String>, Refusal> {
        if part.eq_ignore_ascii_case(UNBOUNDED) || part.eq_ignore_ascii_case("NULL") {
            return Ok(None);
        }
        let kind = match element {
            BigqueryType::Date => "date",
            BigqueryType::Datetime => "datetime",
            _ => "timestamp",
        };
        match temporal_literal(kind, part, at)?.constant {
            Some(Constant::Temporal(value)) => Ok(Some(value)),
            _ => Err(range_refused(format!(
                "no rule writes the range bound `{part}`, in a named zone"
            ))),
        }
    };
    let (lo, hi) = (bound(lo)?, bound(hi)?);
    if let (Some(start), Some(end)) = (&lo, &hi) {
        let ordered = bound_micros(element, start)
            .zip(bound_micros(element, end))
            .map(|(a, b)| a < b);
        match ordered {
            Some(true) => {}
            Some(false) if safe => return Ok(null_of(data_type)),
            Some(false) => {
                return Err(range_refused(format!(
                    "BigQuery rejects `{text}`: its start is not before its end"
                )));
            }
            None => {
                return Err(range_refused(format!(
                    "no rule orders the bounds of `{text}`, written in a named zone"
                )));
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

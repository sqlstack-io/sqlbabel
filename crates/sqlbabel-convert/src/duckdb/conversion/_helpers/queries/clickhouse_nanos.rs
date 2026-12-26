//! DuckDB's nanosecond TIMESTAMP_NS and TIME_NS as ClickHouse's `DateTime64(9, 'UTC')` and `Time64(9)`. A constant converts only inside the range both engines hold alike: ClickHouse moves an instant before 1900 into 1900, and DuckDB raises from `2262-04-11 23:47:16.854775807`, which ClickHouse holds.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::temporal::unit_type;
use crate::duckdb::conversion::_helpers::queries::clickhouse::{literal, unsupported};
use crate::duckdb::conversion::_helpers::queries::clickhouse_casts::{
    clock_fields, number, timestamp,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_dates::{extract, formatted};
use crate::duckdb::conversion::_helpers::queries::clickhouse_times::time_part;
use crate::duckdb::conversion::_helpers::support::tree::node_kind;
use crate::duckdb::conversion::constants::{CLOCK_TEXT_LENGTH, NANOSECOND_DIGITS};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// The parts of a TIMESTAMP_NS that read no fraction of a second.
const WHOLE_PARTS: [&str; 13] = [
    "year",
    "quarter",
    "month",
    "day",
    "dayofmonth",
    "isodow",
    "week",
    "weekofyear",
    "isoyear",
    "dayofweek",
    "hour",
    "minute",
    "second",
];

/// The first DuckDB TIMESTAMP_NS and the last, as the zero-padded text of their dates, clocks and nanoseconds.
const NANO_RANGE: (&str, &str) = (
    "1900-01-01 00:00:00.000000000",
    "2262-04-11 23:47:16.854775806",
);

/// The nanosecond type a cast's `to` names, `TIMESTAMP_NS` or `TIME_NS`; `None` for any other.
pub(crate) fn nano_type(to: &Value) -> Option<DuckdbType> {
    match unit_type(to)? {
        (DuckdbType::Timestamp, NANOSECOND_DIGITS) => Some(DuckdbType::TimestampNs),
        (DuckdbType::Time, NANOSECOND_DIGITS) => Some(DuckdbType::TimeNs),
        _ => None,
    }
}

/// A cast of a string literal or NULL to a nanosecond type, as the typed constant it holds; `None` for any other node.
pub(crate) fn nano_literal(node: &Value) -> Result<Option<Emitted>, Refusal> {
    let Some((constant, data_type)) = nano_constant(node)? else {
        return Ok(None);
    };
    let sql = match constant {
        Constant::Null => "NULL".to_owned(),
        _ => nano_text(&constant)?,
    };
    Ok(Some(Emitted {
        constant: Some(constant),
        ..computed(sql, data_type, true)
    }))
}

/// The constant a cast of a string literal or NULL to a nanosecond type holds; `None` for any other node.
fn nano_constant(node: &Value) -> Result<Option<(Constant, DuckdbType)>, Refusal> {
    let Some(("cast", cast)) = node_kind(node) else {
        return Ok(None);
    };
    let Some(ty) = nano_type(&cast["to"]) else {
        return Ok(None);
    };
    if cast["this"].get("null").is_some() {
        return Ok(Some((Constant::Null, ty)));
    }
    let Some(("literal", literal)) = node_kind(&cast["this"]) else {
        return Err(unsupported("timestamp precision"));
    };
    let (Some("string"), Some(text)) =
        (literal["literal_type"].as_str(), literal["value"].as_str())
    else {
        return Err(unsupported("timestamp precision"));
    };
    let held = match ty {
        DuckdbType::TimestampNs => timestamp(text, NANOSECOND_DIGITS)
            .is_some_and(str::is_empty)
            .then(|| padded(text))
            .is_some_and(|full| (NANO_RANGE.0..=NANO_RANGE.1).contains(&full.as_str())),
        _ => nano_clock(text),
    };
    match held {
        true => Ok(Some((Constant::Temporal(text.to_owned()), ty))),
        false => Err(unsupported("timestamp range")),
    }
}

/// A constant of a nanosecond type as ClickHouse text.
pub(crate) fn nano_text(constant: &Constant) -> Result<String, Refusal> {
    match constant {
        Constant::Temporal(text) => Ok(format!("'{text}'")),
        _ => Err(unsupported("timestamp precision")),
    }
}

/// A timestamp's text with nine fractional digits, so that texts order as their instants do.
fn padded(text: &str) -> String {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    format!("{whole}.{fraction:0<width$}", width = NANOSECOND_DIGITS)
}

/// Whether `text` is a clock `HH:MM:SS` before midnight with at most nine fractional digits.
fn nano_clock(text: &str) -> bool {
    let (clock, fraction) = text.split_once('.').unwrap_or((text, ""));
    let b = clock.as_bytes();
    if b.len() != CLOCK_TEXT_LENGTH || b[2] != b':' || b[5] != b':' {
        return false;
    }
    if text.contains('.')
        && (fraction.is_empty()
            || fraction.len() > NANOSECOND_DIGITS
            || !fraction.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    match (
        number(&clock[..2]),
        number(&clock[3..5]),
        number(&clock[6..8]),
    ) {
        (Some(h), Some(m), Some(s)) => clock_fields(h, m, s),
        _ => false,
    }
}

/// A call over a nanosecond value: `epoch_ns` reads its nanoseconds; calendar parts down to the second and `strftime` without a fraction read a TIMESTAMP_NS as they read a TIMESTAMP; a TIME or TIME_NS part reads its microseconds, which ClickHouse truncates from Time64(9) as DuckDB does. `None` for any other call.
pub(crate) fn nano_call(
    name: &str,
    args: &[(String, DuckdbType)],
    (nodes, log): (&[Value], &ProvenanceLog),
) -> Option<Result<(String, DuckdbType), Refusal>> {
    Some(match (name, args) {
        ("epoch_ns", [(s, DuckdbType::TimestampNs)]) => {
            Ok((format!("toUnixTimestamp64Nano({s})"), DuckdbType::BIGINT))
        }
        ("strftime", [(s, DuckdbType::TimestampNs), _]) => {
            literal(&nodes[1], log).and_then(|format| match format.constant {
                Some(Constant::Text(text))
                    if !["%f", "%g", "%n"].iter().any(|f| text.contains(f)) =>
                {
                    formatted(&text, s, DuckdbType::TimestampNs)
                }
                _ => Err(unsupported("strftime")),
            })
        }
        (part, [(s, DuckdbType::TimestampNs)]) if WHOLE_PARTS.contains(&part) => {
            extract(part, s, DuckdbType::Timestamp)
        }
        (
            part @ ("hour" | "minute" | "second" | "millisecond" | "microsecond"),
            [(s, DuckdbType::Time | DuckdbType::TimeNs)],
        ) => time_part(part, s),
        _ => return None,
    })
}

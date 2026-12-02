//! An interval's field qualifier and precision, `INTERVAL '...' DAY TO MINUTE`, `CAST(x AS interval hour)` and `interval(p)`, as PostgreSQL's `AdjustIntervalForTypmod` applies them: the parts below the lowest field truncated toward zero, without carrying, and the seconds rounded half away from zero to the precision.

use serde_json::{Map, Value};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::datetimes::{
    interval_constant, interval_parts,
};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::typed;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{field, outside, refused};
use crate::postgres::conversion::constants::{
    CAST_RULE, INTERVAL_FIELD_RANGES, INTERVAL_FIELDS, INTERVAL_PRECISION_START,
    MAX_TIMESTAMP_PRECISION, MICROS_PER_HOUR, MICROS_PER_MINUTE, MICROS_PER_SECOND, STRING_LITERAL,
};
use crate::postgres::conversion::models::{Emitted, PostgresType};

/// The field an interval qualifier ends on, which sets what it truncates.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lowest {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
}

/// A qualifier read from a cast target: the field it ends on, and the fractional-second digits it keeps, six for all.
struct Qualifier {
    lowest: Lowest,
    digits: u32,
}

/// The cast of `cast`'s value to an interval with a field qualifier or a precision; `None` when the target is no such interval, for the other cast rules.
pub(crate) fn qualified_interval(
    cast: &Map<String, Value>,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let qualifier = qualifier(field(cast, "to"))?;
    Some(qualifier.and_then(|qualifier| {
        let source = field(cast, "this");
        let _rule = site.log.rule(CAST_RULE);
        if let Some(text) = string_literal(source) {
            return folded(text, &qualifier);
        }
        let value = expression(source, site)?;
        match value.data_type {
            PostgresType::Null => Ok(typed(
                "CAST(NULL AS INTERVAL)".to_owned(),
                PostgresType::Interval,
            )),
            PostgresType::Interval => Ok(typed(
                adjusted(&value.sql, &qualifier),
                PostgresType::Interval,
            )),
            other => Err(refused(
                "cast",
                format!(
                    "no rule converts {} to an interval with a field qualifier or precision",
                    other.name()
                ),
            )),
        }
    }))
}

/// The qualifier a cast target `to` gives an interval: `None` for any other target, an error for a qualifier PostgreSQL rejects.
fn qualifier(to: &Value) -> Option<Result<Qualifier, Refusal>> {
    let data_type = to.get("data_type")?.as_str()?;
    let (fields, precision) = match data_type {
        "interval" => {
            let unit = to.get("unit")?.as_str()?;
            let last = to.get("to").and_then(Value::as_str);
            let (last, precision) = split_precision(last.unwrap_or(unit));
            let first = match to.get("to").and_then(Value::as_str) {
                Some(_) => unit,
                None => last,
            };
            (
                (first.to_ascii_lowercase(), last.to_ascii_lowercase()),
                precision,
            )
        }
        "custom" => {
            let name = to.get("name")?.as_str()?;
            let digits = name
                .strip_prefix(INTERVAL_PRECISION_START)?
                .strip_suffix(')')?;
            return Some(precision_digits(digits).map(|digits| Qualifier {
                lowest: Lowest::Second,
                digits,
            }));
        }
        _ => return None,
    };
    let range = (fields.0.as_str(), fields.1.as_str());
    let lowest = INTERVAL_FIELD_RANGES
        .iter()
        .position(|known| *known == range)
        .map(|_| lowest_field(range.1));
    Some(match (lowest, precision) {
        (None, _) => Err(outside(
            "cast",
            format!(
                "PostgreSQL has no interval qualifier {} TO {}",
                range.0, range.1
            ),
        )),
        (Some(lowest), None) => Ok(Qualifier {
            lowest,
            digits: MAX_TIMESTAMP_PRECISION,
        }),
        (Some(Lowest::Second), Some(digits)) => precision_digits(digits).map(|digits| Qualifier {
            lowest: Lowest::Second,
            digits,
        }),
        (Some(_), Some(_)) => Err(outside(
            "cast",
            "PostgreSQL takes an interval precision only after SECOND".to_owned(),
        )),
    })
}

/// A field with its precision, as `SECOND(3)`, split into the field and the precision's digits.
fn split_precision(field: &str) -> (&str, Option<&str>) {
    match field.split_once('(') {
        Some((name, rest)) => (name, rest.strip_suffix(')')),
        None => (field, None),
    }
}

/// The precision `digits` names, 0 to 6 as PostgreSQL takes it.
fn precision_digits(digits: &str) -> Result<u32, Refusal> {
    match digits.trim().parse::<u32>() {
        Ok(read) if read <= MAX_TIMESTAMP_PRECISION => Ok(read),
        _ => Err(refused(
            "cast",
            format!("no rule converts an interval precision of {digits}"),
        )),
    }
}

/// The field a qualifier's lowest field name is.
fn lowest_field(name: &str) -> Lowest {
    match INTERVAL_FIELDS.iter().position(|known| *known == name) {
        Some(0) => Lowest::Year,
        Some(1) => Lowest::Month,
        Some(2) => Lowest::Day,
        Some(3) => Lowest::Hour,
        Some(4) => Lowest::Minute,
        _ => Lowest::Second,
    }
}

/// The text of a plain string literal node.
fn string_literal(node: &Value) -> Option<&str> {
    let literal = node.get("literal")?;
    (literal.get("literal_type")?.as_str()? == STRING_LITERAL)
        .then(|| literal.get("value")?.as_str())
        .flatten()
}

/// The interval literal `text` read under `qualifier`: a bare integer in the qualifier's lowest field, or text in units or with an hours-minutes-seconds clock, which the qualifier does not reread; refused for any other text.
fn folded(text: &str, qualifier: &Qualifier) -> Result<Emitted, Refusal> {
    let bare = text.trim();
    let parts = match bare.strip_prefix(['-', '+']).unwrap_or(bare) {
        digits if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) => {
            match bare.parse::<i64>() {
                Ok(amount) => in_lowest(amount, qualifier.lowest),
                Err(_) => None,
            }
        }
        _ => interval_parts(text),
    };
    let parts = parts.and_then(|parts| adjusted_parts(parts, qualifier));
    parts
        .map(|parts| typed(interval_constant(parts), PostgresType::Interval))
        .ok_or_else(|| {
            refused(
                "cast",
                format!("no rule reads the interval text '{text}' under a field qualifier as PostgreSQL does"),
            )
        })
}

/// `amount` of the field `lowest`, as months, days and microseconds.
fn in_lowest(amount: i64, lowest: Lowest) -> Option<(i32, i32, i64)> {
    let (months, days, micros) = match lowest {
        Lowest::Year => (amount.checked_mul(12)?, 0, 0),
        Lowest::Month => (amount, 0, 0),
        Lowest::Day => (0, amount, 0),
        Lowest::Hour => (0, 0, amount.checked_mul(MICROS_PER_HOUR)?),
        Lowest::Minute => (0, 0, amount.checked_mul(MICROS_PER_MINUTE)?),
        Lowest::Second => (0, 0, amount.checked_mul(MICROS_PER_SECOND)?),
    };
    let (Ok(months), Ok(days)) = (i32::try_from(months), i32::try_from(days)) else {
        return None;
    };
    Some((months, days, micros))
}

/// `parts` truncated below the qualifier's lowest field and rounded to its digits.
fn adjusted_parts(
    (months, days, micros): (i32, i32, i64),
    qualifier: &Qualifier,
) -> Option<(i32, i32, i64)> {
    let truncated = |unit: i64| micros - micros % unit;
    let (months, days, micros) = match qualifier.lowest {
        Lowest::Year => (months - months % 12, 0, 0),
        Lowest::Month => (months, 0, 0),
        Lowest::Day => (months, days, 0),
        Lowest::Hour => (months, days, truncated(MICROS_PER_HOUR)),
        Lowest::Minute => (months, days, truncated(MICROS_PER_MINUTE)),
        Lowest::Second => (months, days, micros),
    };
    let scale = 10_i64.pow(MAX_TIMESTAMP_PRECISION - qualifier.digits);
    let offset = scale / 2;
    let moved = match micros >= 0 {
        true => micros.checked_add(offset)?,
        false => micros.checked_sub(offset)?,
    };
    Some((months, days, moved - moved % scale))
}

/// The interval column `x` adjusted by `qualifier`, as the parts it drops subtracted from it, DuckDB keeping months, days and microseconds apart as PostgreSQL does.
fn adjusted(x: &str, qualifier: &Qualifier) -> String {
    let months = format!("(datepart('year', {x}) * 12 + datepart('month', {x}))");
    let days = format!("datepart('day', {x})");
    let micros = format!(
        "(datepart('hour', {x}) * {MICROS_PER_HOUR} + datepart('minute', {x}) * {MICROS_PER_MINUTE} + datepart('microseconds', {x}))"
    );
    let below = |unit: i64| format!("to_microseconds({micros} % {unit})");
    let dropped = match qualifier.lowest {
        Lowest::Year => vec![
            format!("to_months(CAST({months} % 12 AS INTEGER))"),
            format!("to_days(CAST({days} AS INTEGER))"),
            format!("to_microseconds({micros})"),
        ],
        Lowest::Month => vec![
            format!("to_days(CAST({days} AS INTEGER))"),
            format!("to_microseconds({micros})"),
        ],
        Lowest::Day => vec![format!("to_microseconds({micros})")],
        Lowest::Hour => vec![below(MICROS_PER_HOUR)],
        Lowest::Minute => vec![below(MICROS_PER_MINUTE)],
        Lowest::Second if qualifier.digits < MAX_TIMESTAMP_PRECISION => {
            let scale = 10_i64.pow(MAX_TIMESTAMP_PRECISION - qualifier.digits);
            let offset = scale / 2;
            vec![format!(
                "to_microseconds(CASE WHEN {micros} >= 0 THEN ({micros} + {offset}) % {scale} - {offset} ELSE ({micros} - {offset}) % {scale} + {offset} END)"
            )]
        }
        Lowest::Second => Vec::new(),
    };
    match dropped.is_empty() {
        true => x.to_owned(),
        false => format!("({x} - {})", dropped.join(" - ")),
    }
}

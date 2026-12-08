//! MAKE_INTERVAL and the JUSTIFY_ functions: an INTERVAL from counts of parts, and one with whole days carried into months or whole hours into days.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    expression, int_constant, is_null,
};
use crate::bigquery::conversion::_helpers::expressions::intervals::{fields, interval_of, known};
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::expressions::temporal::interval_value;
use crate::bigquery::conversion::_helpers::support::guards::{guarded, quoted_text, typed};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{node_kind, outside_function};
use crate::bigquery::conversion::constants::{
    DAY_LIMIT, INTEGER_OVERFLOW_ERROR, INTERVAL_ERROR, MICROS_LIMIT, MONTH_LIMIT, TEMPORAL_RULE,
};
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// The functions this file converts.
const INTERVAL_FUNCTIONS: &[&str] = &[
    MAKE_INTERVAL,
    "JUSTIFY_DAYS",
    "JUSTIFY_HOURS",
    "JUSTIFY_INTERVAL",
];
const MAKE_INTERVAL: &str = "MAKE_INTERVAL";
const JUSTIFY_DAYS: &str = "JUSTIFY_DAYS";
const JUSTIFY_HOURS: &str = "JUSTIFY_HOURS";
/// MAKE_INTERVAL's parameters in order, each named as a named argument names it.
const PARTS: [&str; 6] = ["year", "month", "day", "hour", "minute", "second"];
const YEAR: usize = 0;
const MONTH: usize = 1;
const DAY: usize = 2;
/// The time parameters and the microseconds in one of each.
const TIME_PARTS: [(usize, i128); 3] = [(3, 3_600_000_000), (4, 60_000_000), (5, 1_000_000)];
const MONTHS_PER_YEAR: i128 = 12;
/// The most years whose months an INT64 holds, past which BigQuery's `year * 12` overflows.
const LARGEST_YEARS: i128 = 768_614_336_404_564_650;
const DAYS_PER_MONTH: i128 = 30;
const MICROS_PER_DAY: i128 = 86_400_000_000;

/// `name(arguments)` for MAKE_INTERVAL and the JUSTIFY_ functions; `None` for any other function.
pub(crate) fn interval_call(
    name: &str,
    arguments: &[Value],
    safe: bool,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if !INTERVAL_FUNCTIONS.contains(&name) {
        return None;
    }
    let _rule = site.log.rule(TEMPORAL_RULE);
    if safe {
        return Some(Err(outside_function(
            name,
            "BigQuery rejects the SAFE. prefix on an interval function".to_owned(),
        )));
    }
    Some(match name {
        MAKE_INTERVAL => made(arguments, site),
        _ => justified(name, arguments, site),
    })
}

/// `MAKE_INTERVAL(...)`: months from years and months, which overflow INT64 as BigQuery's do, days, and microseconds from the time parts, each within BigQuery's limits.
fn made(arguments: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let unsupported = || {
        outside_function(
            MAKE_INTERVAL,
            "no rule converts MAKE_INTERVAL with this argument".to_owned(),
        )
    };
    let mut values: [Option<Emitted>; 6] = Default::default();
    for (index, argument) in arguments.iter().enumerate() {
        let (slot, node) = match node_kind(argument) {
            Some(("named_argument", named)) => {
                let parameter = named
                    .get("name")
                    .and_then(|name| name.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                (
                    PARTS
                        .iter()
                        .position(|part| parameter.eq_ignore_ascii_case(part)),
                    named.get("value").unwrap_or(&Value::Null),
                )
            }
            _ => (Some(index), argument),
        };
        let slot = slot
            .filter(|slot| values.get(*slot).is_some_and(Option::is_none))
            .ok_or_else(unsupported)?;
        let value = expression(node, site)?;
        if !matches!(value.data_type, BigqueryType::Int64 | BigqueryType::Null) {
            return Err(unsupported());
        }
        values[slot] = Some(value);
    }
    if values.iter().flatten().any(is_null) {
        return Ok(null_of(BigqueryType::Interval));
    }
    let number = |slot: usize| match &values[slot] {
        None => Some(0),
        Some(value) => int_constant(value).map(i128::from),
    };
    let sql = |slot: usize| values[slot].as_ref().map(|value| value.sql.clone());
    let years = number(YEAR);
    let months = years
        .zip(number(MONTH))
        .map(|(y, m)| y * MONTHS_PER_YEAR + m);
    let micros = TIME_PARTS.iter().try_fold(0, |total, (slot, scale)| {
        Some(total + number(*slot)? * scale)
    });
    let int64 = i128::from(i64::MIN)..=i128::from(i64::MAX);
    let overflow = match (years, months, sql(YEAR), sql(MONTH)) {
        (Some(y), Some(m), ..) => (y.abs() > LARGEST_YEARS || !int64.contains(&m)).then(Vec::new),
        (Some(y), ..) if y.abs() > LARGEST_YEARS => Some(Vec::new()),
        (known_years, _, Some(y), m) => {
            let year_check = known_years
                .is_none()
                .then(|| format!("NOT ({y} BETWEEN -{LARGEST_YEARS} AND {LARGEST_YEARS})"));
            let sum_check = m.map(|m| {
                format!(
                    "NOT ({y}::HUGEINT * 12 + {m} BETWEEN {} AND {})",
                    i64::MIN,
                    i64::MAX
                )
            });
            let checks: Vec<String> = [year_check, sum_check].into_iter().flatten().collect();
            (!checks.is_empty()).then(|| vec![format!("({})", checks.join(" OR "))])
        }
        _ => None,
    };
    if let (Some(months), Some(days), Some(micros)) = (months, number(DAY), micros)
        && overflow.is_none()
    {
        return Ok(interval_of([months, days, micros]));
    }
    let months_sql = match (sql(YEAR), sql(MONTH)) {
        (Some(y), Some(m)) => Some(format!("({y}::HUGEINT * 12 + {m})")),
        (Some(y), None) => Some(format!("({y}::HUGEINT * 12)")),
        (None, m) => m,
    };
    let micros_terms: Vec<String> = TIME_PARTS
        .iter()
        .filter_map(|(slot, scale)| Some(format!("{}::HUGEINT * {scale}", sql(*slot)?)))
        .collect();
    let micros_sql = (!micros_terms.is_empty()).then(|| format!("({})", micros_terms.join(" + ")));
    let checked = [
        (&months_sql, months, MONTH_LIMIT),
        (&sql(DAY), number(DAY), DAY_LIMIT),
        (&micros_sql, micros, MICROS_LIMIT),
    ];
    let past: Vec<String> = checked
        .iter()
        .filter(|(_, value, limit)| value.is_none_or(|value| value.abs() > i128::from(*limit)))
        .filter_map(|(term, _, limit)| {
            Some(format!(
                "NOT ({} BETWEEN -{limit} AND {limit})",
                term.as_deref()?
            ))
        })
        .collect();
    let terms: Vec<String> = [
        months_sql.map(|m| format!("to_months(CAST({m} AS INTEGER))")),
        sql(DAY).map(|d| format!("to_days(CAST({d} AS INTEGER))")),
        micros_sql.map(|u| format!("to_microseconds(CAST({u} AS BIGINT))")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let result = match terms.is_empty() {
        true => interval_value(0, 0, 0).sql,
        false => format!("({})", terms.join(" + ")),
    };
    let range = (!past.is_empty()).then(|| vec![format!("({})", past.join(" OR "))]);
    Ok(guarded(
        vec![(overflow, INTEGER_OVERFLOW_ERROR), (range, INTERVAL_ERROR)],
        result,
        BigqueryType::Interval,
        false,
    ))
}

/// `JUSTIFY_DAYS`, `JUSTIFY_HOURS` or `JUSTIFY_INTERVAL` of an INTERVAL: whole 30-day months, 24-hour days, or both carried up, each part truncated toward zero.
fn justified(name: &str, arguments: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [argument] = arguments else {
        return Err(outside_function(
            name,
            format!("no rule converts {name} without one argument"),
        ));
    };
    let interval = expression(argument, site)?;
    if is_null(&interval) {
        return Ok(null_of(BigqueryType::Interval));
    }
    if interval.data_type != BigqueryType::Interval {
        return Err(outside_function(
            name,
            format!("no rule converts {name} of a {}", interval.data_type.name()),
        ));
    }
    let month_micros = DAYS_PER_MONTH * MICROS_PER_DAY;
    if let Some([m, d, u]) = known(&interval) {
        let parts = match name {
            JUSTIFY_DAYS => {
                let days = m * DAYS_PER_MONTH + d;
                [days / DAYS_PER_MONTH, days % DAYS_PER_MONTH, u]
            }
            JUSTIFY_HOURS => {
                let micros = d * MICROS_PER_DAY + u;
                [m, micros / MICROS_PER_DAY, micros % MICROS_PER_DAY]
            }
            _ => {
                let micros = m * month_micros + d * MICROS_PER_DAY + u;
                [
                    micros / month_micros,
                    micros % month_micros / MICROS_PER_DAY,
                    micros % MICROS_PER_DAY,
                ]
            }
        };
        return Ok(interval_of(parts));
    }
    let [m, d, u] = fields(&interval.sql);
    let error = format!("error({})", quoted_text(INTERVAL_ERROR));
    let sql = match name {
        JUSTIFY_DAYS => format!(
            "(list_transform([{m} * {DAYS_PER_MONTH} + {d}], lambda total_days: CASE WHEN abs(total_days) >= {} THEN {error} ELSE to_months(CAST(total_days // {DAYS_PER_MONTH} AS INTEGER)) + to_days(CAST(total_days % {DAYS_PER_MONTH} AS INTEGER)) END)[1] + to_microseconds({u}))",
            (i128::from(MONTH_LIMIT) + 1) * DAYS_PER_MONTH
        ),
        JUSTIFY_HOURS => format!(
            "(list_transform([{d}::HUGEINT * {MICROS_PER_DAY} + {u}], lambda total_micros: CASE WHEN abs(total_micros) >= {} THEN {error} ELSE to_days(CAST(total_micros // {MICROS_PER_DAY} AS INTEGER)) + to_microseconds(CAST(total_micros % {MICROS_PER_DAY} AS BIGINT)) END)[1] + to_months({m}))",
            (i128::from(DAY_LIMIT) + 1) * MICROS_PER_DAY
        ),
        _ => format!(
            "list_transform([{m}::HUGEINT * {month_micros} + {d}::HUGEINT * {MICROS_PER_DAY} + {u}], lambda total_micros: CASE WHEN abs(total_micros) >= {} THEN {error} ELSE to_months(CAST(total_micros // {month_micros} AS INTEGER)) + to_days(CAST(total_micros % {month_micros} // {MICROS_PER_DAY} AS INTEGER)) + to_microseconds(CAST(total_micros % {MICROS_PER_DAY} AS BIGINT)) END)[1]",
            (i128::from(MONTH_LIMIT) + 1) * month_micros
        ),
    };
    Ok(typed(sql, BigqueryType::Interval))
}

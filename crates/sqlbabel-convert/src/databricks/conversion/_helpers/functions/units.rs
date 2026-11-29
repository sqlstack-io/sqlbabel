//! Functions taking a datetime unit keyword first: TIMESTAMPADD and TIMESTAMPDIFF by each of their names, and TIME_DIFF, in whole units as Spark counts them.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::expressions::operators::as_type;
use crate::databricks::conversion::_helpers::functions::rewrites::small_integer;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{node_kind, outside_function};
use crate::databricks::conversion::constants::{
    DATE_FUNCTION_RULE, MICROS_PER_DAY, MONTH_UNITS, TIME_UNITS, UNIT_ADD_NAMES, UNIT_DAY_ALIAS,
    UNIT_RANGE_ERROR, UNIT_SPAN_MICROS, UNIT_SPAN_MONTHS, UNIT_YEARS,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// `name(unit, a, b)` for a datetime unit keyword, or the refusal of another unit or argument types.
pub(crate) fn unit_call(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let unit = args.first().and_then(unit_word).ok_or_else(|| {
        outside_function(
            name,
            format!("no rule converts {name} of a unit other than a datetime unit keyword"),
        )
    })?;
    let _rule = site.log.rule(DATE_FUNCTION_RULE);
    let values: Vec<Emitted> = args[1..]
        .iter()
        .map(|argument| expression(argument, site))
        .collect::<Result<_, _>>()?;
    let converted = match name {
        "TIME_DIFF" => time_difference(&unit, &values),
        _ if UNIT_ADD_NAMES.contains(&name) => added(&unit, &values),
        _ => difference(&unit, &values),
    };
    converted.ok_or_else(|| {
        let names: Vec<String> = values.iter().map(|value| value.data_type.name()).collect();
        outside_function(
            name,
            format!("no rule converts {name}({unit}, {})", names.join(", ")),
        )
    })
}

/// The unit keyword a unit argument names: the parser's word, or a bare name for TIME_DIFF.
fn unit_word(node: &Value) -> Option<String> {
    let (kind, payload) = node_kind(node)?;
    let word = match kind {
        "var" => payload.get("this")?.as_str()?.to_owned(),
        "column" if payload.get("table").is_none_or(Value::is_null) => {
            payload.get("name")?.get("name")?.as_str()?.to_owned()
        }
        _ => return None,
    };
    let word = word.to_ascii_uppercase();
    let known = TIME_UNITS.iter().any(|(unit, _)| *unit == word)
        || MONTH_UNITS.iter().any(|(unit, _)| *unit == word)
        || word == UNIT_DAY_ALIAS;
    known.then_some(word)
}

/// The microseconds one `unit` holds, DAYOFYEAR counting as DAY.
fn unit_micros(unit: &str) -> Option<i64> {
    let unit = match unit {
        UNIT_DAY_ALIAS => "DAY",
        other => other,
    };
    TIME_UNITS
        .iter()
        .find(|(name, _)| *name == unit)
        .map(|(_, micros)| *micros)
}

fn unit_months(unit: &str) -> Option<i64> {
    MONTH_UNITS
        .iter()
        .find(|(name, _)| *name == unit)
        .map(|(_, months)| *months)
}

/// A value as the wall-clock TIMESTAMP DuckDB counts it in: a DATE at midnight, a TIMESTAMP in the pinned UTC session.
fn wall(value: &Emitted) -> Option<String> {
    match value.data_type {
        DatabricksType::Date | DatabricksType::Timestamp | DatabricksType::TimestampNtz => {
            Some(as_type(value, DatabricksType::TimestampNtz))
        }
        _ => None,
    }
}

/// `x` unless a year of `years` lies outside the years the rules read, which raises.
fn within_years(x: &str, years: &[String]) -> String {
    let (first, last) = UNIT_YEARS;
    let outside: Vec<String> = years
        .iter()
        .map(|t| format!("year({t}) NOT BETWEEN {first} AND {last}"))
        .collect();
    format!(
        "CASE WHEN {} THEN error('{UNIT_RANGE_ERROR}') ELSE {x} END",
        outside.join(" OR ")
    )
}

/// `TIMESTAMPADD(unit, n, t)`: `n` units of microseconds, or of months clamped to the month's end as Java's `plusMonths` does; a DATE adds as a TIMESTAMP.
fn added(unit: &str, values: &[Emitted]) -> Option<Emitted> {
    let [count, value] = values else { return None };
    if !small_integer(count.data_type) {
        return None;
    }
    let base = wall(value)?;
    let n = as_type(count, DatabricksType::BigInt);
    let (step, span) = match (unit_micros(unit), unit_months(unit)) {
        (Some(micros), _) => (
            format!("to_microseconds({n} * {micros})"),
            UNIT_SPAN_MICROS / micros,
        ),
        (_, Some(months)) => (
            format!("to_months(CAST({n} * {months} AS INTEGER))"),
            UNIT_SPAN_MONTHS / months,
        ),
        _ => return None,
    };
    let sum = format!("({base} + {step})");
    let guarded = format!(
        "CASE WHEN {n} IS NULL OR {base} IS NULL THEN NULL WHEN abs({n}) > {span} \
         THEN error('{UNIT_RANGE_ERROR}') ELSE {} END",
        within_years(&sum, &[sum.clone(), base.clone()])
    );
    Some(match value.data_type {
        DatabricksType::TimestampNtz => typed(
            format!("CAST(({guarded}) AS TIMESTAMP)"),
            DatabricksType::TimestampNtz,
        ),
        _ => typed(
            format!("CAST(({guarded}) AS TIMESTAMPTZ)"),
            DatabricksType::Timestamp,
        ),
    })
}

/// `whole` over `size` toward zero, as Java's long division truncates.
fn toward_zero(whole: &str, size: i64) -> String {
    format!("(sign({whole}) * (abs({whole}) // {size}))")
}

/// `TIMESTAMPDIFF(unit, a, b)`: whole microsecond units of `b - a` toward zero; months as Java's `LocalDateTime.until`.
fn difference(unit: &str, values: &[Emitted]) -> Option<Emitted> {
    let [start, end] = values else { return None };
    let zoned = |value: &Emitted| value.data_type != DatabricksType::TimestampNtz;
    if zoned(start) != zoned(end) {
        return None;
    }
    let (s, e) = (wall(start)?, wall(end)?);
    let count = match (unit_micros(unit), unit_months(unit)) {
        (Some(micros), _) if unit != UNIT_DAY_ALIAS => {
            toward_zero(&format!("(epoch_us({e}) - epoch_us({s}))"), micros)
        }
        (_, Some(months)) => {
            let (sd, ed) = (format!("CAST({s} AS DATE)"), format!("CAST({e} AS DATE)"));
            let clock =
                |t: &str, d: &str| format!("(epoch_us({t}) - epoch_us(CAST({d} AS TIMESTAMP)))");
            let (st, et) = (clock(&s, &sd), clock(&e, &ed));
            let moved = format!(
                "(CASE WHEN {ed} > {sd} AND {et} < {st} THEN {ed} - 1 \
                 WHEN {ed} < {sd} AND {et} > {st} THEN {ed} + 1 ELSE {ed} END)"
            );
            let packed = |d: &str| {
                format!("((CAST(year({d}) AS BIGINT) * 12 + month({d})) * 32 + day({d}))")
            };
            let between = toward_zero(&format!("({} - {})", packed(&moved), packed(&sd)), 32);
            let whole = toward_zero(&between, months);
            within_years(&whole, &[s.clone(), e.clone()])
        }
        _ => return None,
    };
    Some(typed(
        format!("CAST(({count}) AS BIGINT)"),
        DatabricksType::BigInt,
    ))
}

/// `TIME_DIFF(unit, a, b)` of TIMEs: whole units of `b - a` below a day, toward zero.
fn time_difference(unit: &str, values: &[Emitted]) -> Option<Emitted> {
    let [start, end] = values else { return None };
    let times = [start, end]
        .iter()
        .all(|value| value.data_type == DatabricksType::Time);
    let micros = unit_micros(unit).filter(|micros| *micros < MICROS_PER_DAY)?;
    let clock = |t: &str| {
        format!(
            "(CAST(hour({t}) AS BIGINT) * 3600000000 + CAST(minute({t}) AS BIGINT) * 60000000 + microsecond({t}))"
        )
    };
    times.then(|| {
        typed(
            format!(
                "CAST({} AS BIGINT)",
                toward_zero(
                    &format!("({} - {})", clock(&end.sql), clock(&start.sql)),
                    micros
                )
            ),
            DatabricksType::BigInt,
        )
    })
}

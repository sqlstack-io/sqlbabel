//! Functions taking a datetime unit keyword first: TIMESTAMPADD and TIMESTAMPDIFF by each of their names, in whole units as Spark counts them.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::expressions::operators::as_type;
use crate::databricks::conversion::_helpers::functions::rewrites::small_integer;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, node_kind, outside_function, refused_function,
};
use crate::databricks::conversion::_helpers::support::typing::recorded_rejection;
use crate::databricks::conversion::constants::{
    DATE_FUNCTION_RULE, MONTH_UNITS, TIME_DIFF_UNIT_MICROS, TIME_UNITS, UNIT_ADD_NAMES,
    UNIT_DAY_ALIAS, UNIT_RANGE_ERROR, UNIT_SPAN_MICROS, UNIT_SPAN_MONTHS, UNIT_YEARS,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted, Literal};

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
        _ if UNIT_ADD_NAMES.contains(&name) => added(&unit, &values),
        _ => difference(&unit, &values),
    };
    converted.ok_or_else(|| {
        let names: Vec<String> = values.iter().map(|value| value.data_type.name()).collect();
        let arguments = format!("{unit}, {}", names.join(", "));
        let reason = format!("no rule converts {name}({arguments})");
        match recorded_rejection(name, &arguments) {
            true => outside_function(name, reason),
            false => refused_function(name, reason),
        }
    })
}

/// The rejection of `name(unit, a, b)` whose unit is a datetime unit keyword written as a bare name, which Databricks reads as a column it cannot resolve; `None` for any other first argument.
pub(crate) fn bare_unit_rejection(name: &str, args: &[Value]) -> Result<Option<Refusal>, Refusal> {
    let word = match args
        .first()
        .and_then(|first| node_kind(first).map(|kind| (first, kind)))
    {
        Some((first, ("var", _))) => unit_word(first),
        Some((_, ("column", Value::Object(column)))) if field(column, "table").is_null() => {
            Some(identifier(field(column, "name"))?.to_ascii_uppercase())
        }
        _ => None,
    };
    let Some(word) = word else {
        return Ok(None);
    };
    Ok((unit_micros(&word).is_some() || unit_months(&word).is_some()).then(|| {
        outside_function(
            name,
            format!("Databricks reads the unit {word} written as a name in {name} as a column, and rejects it unresolved"),
        )
    }))
}

/// The unit keyword a unit argument names, as the parser reads it.
fn unit_word(node: &Value) -> Option<String> {
    let (kind, payload) = node_kind(node)?;
    let word = match kind {
        "var" => payload.get("this")?.as_str()?.to_owned(),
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

/// `TIME_DIFF(unit, a, b)` of TIMEs for a literal unit of at most an hour, matched ignoring case: whole units of `b - a` toward zero.
pub(crate) fn time_difference(values: &[Emitted]) -> Option<Emitted> {
    let [unit, start, end] = values else {
        return None;
    };
    let Some(Literal::Text(unit)) = &unit.literal else {
        return None;
    };
    let micros = unit_micros(&unit.to_ascii_uppercase())
        .filter(|micros| *micros <= TIME_DIFF_UNIT_MICROS)?;
    let time = |value: &Emitted| value.data_type == DatabricksType::Time;
    if !time(start) || !time(end) {
        return None;
    }
    let whole = format!("(epoch_us({}) - epoch_us({}))", end.sql, start.sql);
    Some(typed(
        format!("CAST({} AS BIGINT)", toward_zero(&whole, micros)),
        DatabricksType::BigInt,
    ))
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

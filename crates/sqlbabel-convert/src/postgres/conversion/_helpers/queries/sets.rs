//! A set-returning call in a select list: its rows as a lateral source DuckDB numbers, ordered after the query's keys as PostgreSQL emits them.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};

use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::json::json_set;
use crate::postgres::conversion::_helpers::expressions::jsonpath::jsonpath_set;
use crate::postgres::conversion::_helpers::expressions::literals::{Decimal, typed};
use crate::postgres::conversion::_helpers::expressions::operators::coerced;
use crate::postgres::conversion::_helpers::expressions::patterns::split_list;
use crate::postgres::conversion::_helpers::expressions::snapshots::snapshot_set;
use crate::postgres::conversion::_helpers::expressions::tsearch::tsearch_set;
use crate::postgres::conversion::_helpers::functions::calls::argument_families;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, list, node_kind, outside_function, quoted, refused, refused_function, understood,
};
use crate::postgres::conversion::_helpers::support::typing::as_numeric;
use crate::postgres::conversion::constants::{
    GENERATE_SERIES, JSON_RULE, MAX_DECIMAL_PRECISION, ONE_DIGITS, PATTERN_RULE, SET_ELEMENT,
    SET_FUNCTIONS, SET_POSITION, SET_RELATION, SET_RULE, SNAPSHOT_RULE, SPLIT_SETS,
    TEXT_SEARCH_RULE,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// A select item's set-returning call: its name, and the DuckDB table function and element its rows come from; `None` when the item makes no such call.
pub(crate) fn set_call(item: &Value, site: Site<'_>) -> Option<Result<(String, Emitted), Refusal>> {
    let Some(("alias", alias)) = node_kind(item) else {
        return None;
    };
    let Ok(alias) = understood(alias, "alias", &["this", "alias"]) else {
        return None;
    };
    let Some(("function", call)) = node_kind(field(alias, "this")) else {
        return None;
    };
    let name = call.get("name").and_then(Value::as_str)?;
    if !SET_FUNCTIONS.contains(&name) {
        return None;
    }
    let _rule = site.log.rule(SET_RULE);
    Some(
        source(name, call, site).map_err(|refusal| match refusal.category {
            RefusalCategory::MissingRule => refused_function(name, refusal.reason),
            _ => outside_function(name, refusal.reason),
        }),
    )
}

/// The table function of one set-returning call and the element each of its rows holds.
fn source(name: &str, call: &Value, site: Site<'_>) -> Result<(String, Emitted), Refusal> {
    use PostgresType as T;
    let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return Err(refused(
            "function",
            format!("no rule reads a set quantifier on {name}"),
        ));
    }
    let args: Vec<Emitted> = list(call, "args")
        .iter()
        .map(|argument| expression(argument, site))
        .collect::<Result<_, _>>()?;
    site.log.call(name, argument_families(&args));
    let element = format!("{}.{}", quoted(SET_RELATION), quoted(SET_ELEMENT));
    let unsupported = || {
        let reason = format!(
            "no rule converts {name} of {}",
            args.iter()
                .map(|value| value.data_type.name())
                .collect::<Vec<_>>()
                .join(", ")
        );
        let no_series = |value: &Emitted| {
            matches!(value.data_type, T::Text | T::Boolean) || value.data_type.element().is_some()
        };
        match name == GENERATE_SERIES && !args.iter().any(no_series) {
            true => refused_function(name, reason),
            false => outside_function(name, reason),
        }
    };
    if let Some((_, list)) = SPLIT_SETS.iter().find(|(set, _)| *set == name) {
        let _rule = site.log.rule(PATTERN_RULE);
        let list = split_list(name, list, &args)?;
        let (rows, element_type) = match name {
            "regexp_matches" => (
                format!("list_filter([{}], lambda m: m IS NOT NULL)", list.sql),
                T::TextArray,
            ),
            _ => (list.sql, T::Text),
        };
        return Ok((format!("unnest({rows})"), typed(element, element_type)));
    }
    if let Some(set) = jsonpath_set(name, &args) {
        let _rule = site.log.rule(JSON_RULE);
        return set.map(|list| (list, typed(element, T::Jsonb)));
    }
    if let Some(set) = snapshot_set(name, &args, &element) {
        let _rule = site.log.rule(SNAPSHOT_RULE);
        return set;
    }
    if let Some(set) = tsearch_set(name, &args, &element) {
        let _rule = site.log.rule(TEXT_SEARCH_RULE);
        return Ok(set);
    }
    if let Some(set) = json_set(name, &args, &element) {
        let _rule = site.log.rule(JSON_RULE);
        return set;
    }
    let whole = |value: &Emitted| matches!(value.data_type, T::Integer | T::SmallInt | T::Null);
    match (name, args.as_slice()) {
        ("unnest", [array]) => {
            let element_type = array.data_type.element().ok_or_else(unsupported)?;
            Ok((
                format!("unnest({})", array.sql),
                typed(element, element_type),
            ))
        }
        ("generate_series", [start, stop])
            if start.data_type != T::Null || stop.data_type != T::Null =>
        {
            let series = match (start.data_type, stop.data_type) {
                _ if whole(start) && whole(stop) => T::Integer,
                (
                    T::BigInt | T::Integer | T::SmallInt | T::Null,
                    T::BigInt | T::Integer | T::SmallInt | T::Null,
                ) => T::BigInt,
                _ if [start, stop]
                    .iter()
                    .all(|value| value.data_type.is_exact() || value.data_type == T::Null) =>
                {
                    return numeric_series(start, stop, &element).ok_or_else(unsupported);
                }
                _ => return Err(unsupported()),
            };
            Ok((
                format!(
                    "generate_series({}, {})",
                    coerced(start, series, name)?,
                    coerced(stop, series, name)?
                ),
                typed(
                    format!("CAST({element} AS {})", series.duckdb_name()),
                    series,
                ),
            ))
        }
        ("generate_subscripts", [array, dimension]) if whole(dimension) => {
            array.data_type.element().ok_or_else(unsupported)?;
            let last = match &dimension.literal {
                Some(Literal::Number(digits)) if digits == ONE_DIGITS => {
                    format!("len({})", array.sql)
                }
                _ => format!(
                    "CASE WHEN {} = 1 THEN len({}) END",
                    dimension.sql, array.sql
                ),
            };
            Ok((
                format!("generate_series(1, {last})"),
                typed(format!("CAST({element} AS INTEGER)"), T::Integer),
            ))
        }
        _ => Err(unsupported()),
    }
}

/// `generate_series(start, stop)` of numerics: `start`, `start + 1` and on while at most `stop`, each at `start`'s scale, as PostgreSQL adds a step of scale 0, in DECIMAL for an integer `start` unless both ends are literals whose sum BIGINT holds. DuckDB's series takes only integers, so it counts the steps, `floor(stop - start)` of them past the first, folded where both are literals, and adds each, the series' `element`, to `start`. A NULL gives no rows.
fn numeric_series(start: &Emitted, stop: &Emitted, element: &str) -> Option<(String, Emitted)> {
    let (_, scale) = as_numeric(match start.data_type {
        PostgresType::Null => stop.data_type,
        data_type => data_type,
    })?;
    let steps = match (&start.literal, &stop.literal) {
        (Some(Literal::Number(first)), Some(Literal::Number(last))) => {
            let (first, last) = (Decimal::parse(first)?, Decimal::parse(last)?);
            let common = first.scale.max(last.scale);
            let unscaled = |value: &Decimal| match value.rounded(common).digits.parse::<i128>() {
                Ok(digits) => Some(if value.negative { -digits } else { digits }),
                Err(_) => None,
            };
            let Ok(exponent) = u32::try_from(common) else {
                return None;
            };
            let unit = 10_i128.checked_pow(exponent)?;
            (unscaled(&last)?.checked_sub(unscaled(&first)?)?)
                .div_euclid(unit)
                .to_string()
        }
        _ => format!("CAST(floor({} - {}) AS BIGINT)", stop.sql, start.sql),
    };
    let data_type = PostgresType::Numeric {
        precision: MAX_DECIMAL_PRECISION,
        scale,
        declared: false,
        uniform: start.data_type.value_scale().is_some(),
    };
    let fits = match (&start.literal, steps.parse::<i64>()) {
        (Some(Literal::Number(first)), Ok(steps)) => first
            .parse::<i64>()
            .is_ok_and(|first| first.checked_add(steps).is_some()),
        _ => false,
    };
    let first = match start.data_type {
        PostgresType::Numeric { .. } | PostgresType::Null => start.sql.clone(),
        _ if fits => start.sql.clone(),
        _ => format!(
            "CAST({} AS DECIMAL({MAX_DECIMAL_PRECISION}, {scale}))",
            start.sql
        ),
    };
    Some((
        format!("generate_series(0, {steps})"),
        typed(format!("{first} + {element}"), data_type),
    ))
}

/// The lateral source of a set-returning call's rows, numbered in the order the call makes them.
pub(crate) fn lateral(source: &str) -> String {
    format!(
        "LATERAL {source} WITH ORDINALITY AS {}({}, {})",
        quoted(SET_RELATION),
        quoted(SET_ELEMENT),
        quoted(SET_POSITION)
    )
}

/// The ordering key after the query's own: each input row's set rows in the order the call made them.
pub(crate) fn position() -> String {
    format!("{}.{}", quoted(SET_RELATION), quoted(SET_POSITION))
}

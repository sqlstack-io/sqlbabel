//! A set-returning call in a select list: its rows as a lateral source DuckDB numbers, ordered after the query's keys as PostgreSQL emits them.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};

use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::json::json_set;
use crate::postgres::conversion::_helpers::expressions::jsonpath::jsonpath_set;
use crate::postgres::conversion::_helpers::expressions::literals::typed;
use crate::postgres::conversion::_helpers::expressions::operators::coerced;
use crate::postgres::conversion::_helpers::expressions::patterns::split_list;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, list, node_kind, outside_function, quoted, refused, refused_function, understood,
};
use crate::postgres::conversion::constants::{
    GENERATE_SERIES, JSON_RULE, ONE_DIGITS, PATTERN_RULE, SET_ELEMENT, SET_FUNCTIONS, SET_POSITION,
    SET_RELATION, SET_RULE, SPLIT_SETS,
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

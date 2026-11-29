//! A block's `GROUP BY`: its keys, the outputs `GROUP BY ALL` groups by, and `ROLLUP`, `CUBE` and `GROUPING SETS`.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    flag, list, node_kind, outside, refused, understood,
};
use crate::databricks::conversion::constants::{
    AGGREGATE_CALL_KIND, AGGREGATES, CALENDAR_EQUALITY, FLOAT_ELEMENTS, FUNCTION_KIND,
    GROUPING_SET_FUNCTIONS, GROUPING_SETS, ORDERED_PICKS, TUPLE_KIND, WITHIN_GROUP_KIND,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// The `GROUP BY` clause, or none for `GROUP BY ALL` over aggregates only, a global aggregate; `outputs` are the block's results, each with whether its expression holds an aggregate.
pub(crate) fn group_by(
    group_by: &Value,
    outputs: &[(&Emitted, bool)],
    site: Site<'_>,
) -> Result<Option<String>, Refusal> {
    let group = understood(
        group_by,
        "group_by",
        &["expressions", "all", "with_modifier"],
    )?;
    let keys: Vec<String> = match flag(group, "all") {
        true => outputs
            .iter()
            .filter(|(_, aggregated)| !aggregated)
            .map(|(output, _)| key((*output).clone()))
            .collect::<Result<_, _>>()?,
        false => list(group, "expressions")
            .iter()
            .map(|item| grouping(item, site))
            .collect::<Result<_, _>>()?,
    };
    Ok((!keys.is_empty()).then(|| format!(" GROUP BY {}", keys.join(", "))))
}

/// Whether `node` calls an aggregate outside a window, as `GROUP BY ALL` leaves such an output ungrouped.
pub(crate) fn aggregates(node: &Value) -> bool {
    match node {
        Value::Object(fields) => fields.iter().any(|(kind, payload)| {
            kind == AGGREGATE_CALL_KIND
                || kind == WITHIN_GROUP_KIND
                || (kind == FUNCTION_KIND && aggregate_name(payload))
                || aggregates(payload)
        }),
        Value::Array(items) => items.iter().any(aggregates),
        _ => false,
    }
}

/// Whether a call's `name` is an aggregate's, or FIRST's or LAST's.
fn aggregate_name(call: &Value) -> bool {
    let name = call
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase();
    AGGREGATES.iter().any(|(aggregate, _)| *aggregate == name)
        || ORDERED_PICKS.contains(&name.as_str())
}

/// An expression that is no literal: a literal number in `GROUP BY` or `ORDER BY` is a position.
pub(crate) fn not_positional(emitted: Emitted, kind: &str) -> Result<Emitted, Refusal> {
    match emitted.literal {
        Some(_) => Err(refused(
            kind,
            format!("no rule converts a literal in {kind}, which may name a position"),
        )),
        None => Ok(emitted),
    }
}

/// One `GROUP BY` item: a key, or `ROLLUP`, `CUBE` or `GROUPING SETS` of keys.
fn grouping(item: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let Some((FUNCTION_KIND, call)) = node_kind(item) else {
        return key(expression(item, site)?);
    };
    let name = call
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase();
    if !GROUPING_SET_FUNCTIONS.contains(&name.as_str()) {
        return key(expression(item, site)?);
    }
    let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
    let mut sets: Vec<String> = Vec::new();
    for argument in list(call, "args") {
        let set = match (name.as_str(), node_kind(argument)) {
            (_, Some((FUNCTION_KIND, nested)))
                if nested
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_ascii_uppercase)
                    .is_some_and(|nested| GROUPING_SET_FUNCTIONS.contains(&nested.as_str())) =>
            {
                return Err(refused(
                    "group_by",
                    format!("no rule converts a grouping set nested in {name}"),
                ));
            }
            (GROUPING_SETS, Some((TUPLE_KIND, tuple))) => {
                let tuple = understood(tuple, "tuple", &["expressions"])?;
                let keys: Vec<String> = list(tuple, "expressions")
                    .iter()
                    .map(|item| key(expression(item, site)?))
                    .collect::<Result<_, _>>()?;
                format!("({})", keys.join(", "))
            }
            (GROUPING_SETS, _) => format!("({})", key(expression(argument, site)?)?),
            (_, Some((TUPLE_KIND, _))) => {
                return Err(refused(
                    "group_by",
                    format!("no rule converts a composite column in {name}"),
                ));
            }
            _ => key(expression(argument, site)?)?,
        };
        sets.push(set);
    }
    if sets.is_empty() {
        return Err(refused("group_by", format!("{name} of nothing")));
    }
    Ok(format!("{name} ({})", sets.join(", ")))
}

/// A grouping key's SQL, refused where DuckDB would read it as a position or Databricks groups it otherwise.
fn key(key: Emitted) -> Result<String, Refusal> {
    let key = not_positional(key, "group_by")?;
    if key.data_type == DatabricksType::CalendarInterval {
        return Err(refused("group_by", CALENDAR_EQUALITY.to_owned()));
    }
    if matches!(key.data_type, DatabricksType::Array(element) if element.is_float()) {
        return Err(refused("group_by", FLOAT_ELEMENTS.to_owned()));
    }
    if let DatabricksType::Map(..) = key.data_type {
        return Err(outside(
            "group_by",
            "Databricks rejects grouping by a map".to_owned(),
        ));
    }
    Ok(key.sql)
}

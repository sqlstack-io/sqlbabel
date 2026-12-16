//! A query block's `GROUP BY` keys, an alias or ordinal written as the output's ordinal, `ALL` spelled out.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{expression, rendered};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, outside, refused, understood,
};
use crate::bigquery::conversion::constants::{AGGREGATE_FUNCTIONS, GROUPING_CONSTRUCTS};
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// The DuckDB keys of `group_by`; `outputs` are the block's results and `keyed` says which ones `GROUP BY ALL` groups by.
pub(crate) fn group_by(
    group_by: &Value,
    outputs: &[(String, Emitted)],
    keyed: &[bool],
    site: Site<'_>,
) -> Result<String, Refusal> {
    let group_by = understood(group_by, "group_by", &["expressions", "all"])?;
    if flag(group_by, "all") {
        let keys: Vec<String> = keyed
            .iter()
            .enumerate()
            .filter(|(_, keyed)| **keyed)
            .map(|(index, _)| ordinal_key(index + 1, outputs))
            .collect::<Result<_, _>>()?;
        if keys.is_empty() {
            return Err(outside(
                "group_by",
                "GROUP BY ALL here groups by no select item".to_owned(),
            ));
        }
        return Ok(keys.join(", "));
    }
    let keys: Vec<String> = list(group_by, "expressions")
        .iter()
        .map(|item| key(item, outputs, site))
        .collect::<Result<_, _>>()?;
    Ok(keys.join(", "))
}

/// Whether a select item may hold an aggregate or window call, which SQL computes before ORDER BY and LIMIT.
pub(crate) fn aggregates_or_windows(item: &Value) -> bool {
    holds(item, &aggregate_or_window) != Some(false)
}

/// Whether `GROUP BY ALL` groups by a select item: it reads a column of the block and holds no aggregate or window call.
pub(crate) fn groups_under_all(item: &Value) -> bool {
    holds(item, &aggregate_or_window) == Some(false) && holds(item, &reads_column) == Some(true)
}

/// One key: an ordinal, an alias, ROLLUP, CUBE or GROUPING SETS of keys, or an expression of the block's columns.
fn key(item: &Value, outputs: &[(String, Emitted)], site: Site<'_>) -> Result<String, Refusal> {
    match node_kind(item) {
        Some(("literal", literal)) if field_text(literal, "literal_type") == Some("number") => {
            match field_text(literal, "value").map(str::parse::<usize>) {
                Some(Ok(position)) => ordinal_key(position, outputs),
                _ => Err(refused(
                    "group_by",
                    "GROUP BY names no select item".to_owned(),
                )),
            }
        }
        Some(("column", column)) if column.get("table").is_none_or(Value::is_null) => {
            let column = understood(column, "column", &["name", "table"])?;
            let name = identifier(field(column, "name"))?;
            match outputs
                .iter()
                .position(|(output, _)| output.eq_ignore_ascii_case(&name))
            {
                Some(index) => ordinal_key(index + 1, outputs),
                None => expression_key(item, site),
            }
        }
        Some(("function", function)) => {
            let name = field_text(function, "name").unwrap_or_default();
            match GROUPING_CONSTRUCTS.contains(&name) {
                true => {
                    let function =
                        understood(function, "function", &["name", "args", "set_quantifier"])?;
                    let parts: Vec<String> = list(function, "args")
                        .iter()
                        .map(|part| grouping_part(part, outputs, site))
                        .collect::<Result<_, _>>()?;
                    Ok(format!("{name}({})", parts.join(", ")))
                }
                false => expression_key(item, site),
            }
        }
        Some(("tuple", _)) => Err(refused(
            "group_by",
            "no rule converts a parenthesized list of GROUP BY keys".to_owned(),
        )),
        _ => expression_key(item, site),
    }
}

/// An argument of ROLLUP, CUBE or GROUPING SETS: a key, or a parenthesized set of keys, `()` grouping by nothing.
fn grouping_part(
    part: &Value,
    outputs: &[(String, Emitted)],
    site: Site<'_>,
) -> Result<String, Refusal> {
    match node_kind(part) {
        Some(("tuple", tuple)) => {
            let tuple = understood(tuple, "tuple", &["expressions"])?;
            let keys: Vec<String> = list(tuple, "expressions")
                .iter()
                .map(|item| key(item, outputs, site))
                .collect::<Result<_, _>>()?;
            Ok(format!("({})", keys.join(", ")))
        }
        _ => key(part, outputs, site),
    }
}

/// The output at 1-based `position`, written as its ordinal.
fn ordinal_key(position: usize, outputs: &[(String, Emitted)]) -> Result<String, Refusal> {
    let (_, output) = position
        .checked_sub(1)
        .and_then(|index| outputs.get(index))
        .ok_or_else(|| refused("group_by", "GROUP BY names no select item".to_owned()))?;
    keyable(output.data_type)?;
    Ok(position.to_string())
}

/// An expression key over the block's columns.
fn expression_key(item: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let key = expression(item, site)?;
    keyable(key.data_type)?;
    Ok(match key.constant.is_some() {
        true => rendered(&key),
        false => key.sql,
    })
}

/// Reject keys whose equality or representative value the conversion cannot preserve.
pub(crate) fn keyable(data_type: BigqueryType) -> Result<(), Refusal> {
    match data_type {
        BigqueryType::Geography => Err(outside(
            "expression",
            "BigQuery does not compare GEOGRAPHY keys; use ST_ASTEXT to compare text explicitly".to_owned(),
        )),
        BigqueryType::Float64 => Err(outside(
            "group_by",
            "a FLOAT64 key keeps -0.0 or 0.0 as the first row of its group has it, which DuckDB does not".to_owned(),
        )),
        BigqueryType::Interval => Err(outside(
            "group_by",
            "an INTERVAL key groups 1 MONTH with 30 DAY but keeps whichever its first row has, which DuckDB does not".to_owned(),
        )),
        array if array.array_element().is_some() => Err(outside(
            "group_by",
            "BigQuery groups no ARRAY values".to_owned(),
        )),
        BigqueryType::Json => Err(outside(
            "group_by",
            "BigQuery groups no JSON values".to_owned(),
        )),
        BigqueryType::Struct(_) => Err(outside(
            "group_by",
            "no rule groups or sorts STRUCT values".to_owned(),
        )),
        _ => Ok(()),
    }
}

/// Whether some node of `item` outside its subqueries passes `test`; `None` when `item` is no node at all.
fn holds(item: &Value, test: &dyn Fn(&str, &Value) -> bool) -> Option<bool> {
    let (kind, payload) = node_kind(item)?;
    if test(kind, payload) {
        return Some(true);
    }
    if matches!(kind, "subquery" | "select" | "exists") {
        return Some(false);
    }
    let children = payload
        .as_object()
        .into_iter()
        .flat_map(|object| object.values())
        .flat_map(|value| match value {
            Value::Array(items) => items.iter().collect::<Vec<_>>(),
            value => vec![value],
        });
    Some(
        children
            .into_iter()
            .any(|child| holds(child, test) == Some(true)),
    )
}

fn aggregate_or_window(kind: &str, payload: &Value) -> bool {
    match kind {
        "aggregate_function" | "window_function" => true,
        "function" => field_text(payload, "name").is_some_and(|name| {
            AGGREGATE_FUNCTIONS
                .iter()
                .any(|aggregate| aggregate.eq_ignore_ascii_case(name))
        }),
        _ => false,
    }
}

fn reads_column(kind: &str, _: &Value) -> bool {
    matches!(kind, "column")
}

/// The text of a node payload's field `name`.
fn field_text<'a>(payload: &'a Value, name: &str) -> Option<&'a str> {
    payload.get(name).and_then(Value::as_str)
}

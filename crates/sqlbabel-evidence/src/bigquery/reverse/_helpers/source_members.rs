//! A DuckDB case's query collecting each group's values where it picks one row's value with no ORDER BY.

use duckdb::Connection;
use serde_json::{Value, json};

use crate::bigquery::reverse::constants::{PICKS_SKIPPING_NULL, ROW_PICKS};
use crate::replay::constants::{MEMBERS_FUNCTION, SELECT_ITEMS};

/// `sql` with each result column that is a bare `first`, `last`, `arbitrary` or `any_value` call listing the values it may return: every value of the group for the first three, the values that are not NULL for `any_value`; never run.
pub(crate) fn source_members(sql: &str) -> Result<String, String> {
    let connection = Connection::open_in_memory().map_err(|error| error.to_string())?;
    let serialized: String = connection
        .query_row("SELECT json_serialize_sql(?)", [sql], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    let mut parsed: Value = serde_json::from_str(&serialized).map_err(|error| error.to_string())?;
    if parsed.get("error").and_then(Value::as_bool) != Some(false) {
        return Err("DuckDB cannot serialise the case's query".to_owned());
    }
    let calls = picks_in(&parsed);
    let single = parsed
        .get("statements")
        .and_then(Value::as_array)
        .is_some_and(|statements| statements.len() == 1);
    let mut listed = 0;
    if let Some(items) = parsed
        .pointer_mut(&format!("/statements/0/node/{SELECT_ITEMS}"))
        .filter(|_| single)
        .and_then(Value::as_array_mut)
    {
        for item in items.iter_mut().filter(|item| is_pick(item)) {
            listed += 1;
            *item = listing(item.take());
        }
    }
    if calls == 0 || listed != calls {
        return Err(
            "a call picking one row's value is not a whole result column of the outer SELECT everywhere it is made"
                .to_owned(),
        );
    }
    connection
        .query_row(
            "SELECT json_deserialize_sql(?)",
            [parsed.to_string()],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())
}

/// Whether `node` calls `first`, `last`, `arbitrary` or `any_value` with no ORDER BY and no DISTINCT.
fn is_pick(node: &Value) -> bool {
    node.get("class").and_then(Value::as_str) == Some("FUNCTION")
        && node
            .get("function_name")
            .and_then(Value::as_str)
            .is_some_and(|name| ROW_PICKS.contains(&name))
        && node
            .pointer("/order_bys/orders")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty)
        && node.get("distinct").and_then(Value::as_bool) != Some(true)
}

/// How many calls under `node` pick one row's value.
fn picks_in(node: &Value) -> usize {
    match node {
        Value::Object(fields) => {
            usize::from(is_pick(node)) + fields.values().map(picks_in).sum::<usize>()
        }
        Value::Array(items) => items.iter().map(picks_in).sum(),
        _ => 0,
    }
}

/// The call `node` as `list` of its argument, keeping only values that are not NULL where the call skips NULLs.
fn listing(node: Value) -> Value {
    let mut node = node;
    let skips_null = node
        .get("function_name")
        .and_then(Value::as_str)
        .is_some_and(|name| PICKS_SKIPPING_NULL.contains(&name));
    let argument = node.pointer("/arguments/0/expression").cloned();
    if let (true, Some(argument)) = (skips_null, argument) {
        let not_null = json!({
            "class": "OPERATOR",
            "type": "OPERATOR_IS_NOT_NULL",
            "alias": "",
            "children": [argument]
        });
        let filter = match node.get_mut("filter").map(Value::take) {
            Some(existing) if !existing.is_null() => json!({
                "class": "CONJUNCTION",
                "type": "CONJUNCTION_AND",
                "alias": "",
                "children": [existing, not_null]
            }),
            _ => not_null,
        };
        node["filter"] = filter;
    }
    node["function_name"] = MEMBERS_FUNCTION.into();
    if let Some(path) = node.pointer_mut("/qualified_name/path") {
        *path = Value::from(vec![MEMBERS_FUNCTION]);
    }
    node
}

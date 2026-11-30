//! Renaming a serialised query's `any_value` result columns to collect each group's values.

use serde_json::{Map, Value, json};

use crate::replay::constants::{MEMBER_FUNCTION, MEMBERS_FUNCTION, SELECT_ITEMS};

/// `node` with its `any_value` result columns renamed, through an output wrapper's replacements, and how many.
pub(crate) fn renamed_result_columns(node: Value) -> (Value, usize) {
    if node.get("type").and_then(Value::as_str) != Some("SELECT_NODE") {
        return (node, 0);
    }
    if !is_output_wrapper(&node) {
        let (node, _, count) = renamed_items(node);
        return (node, count);
    }
    let mut node = node;
    let inner = node
        .pointer_mut("/from_table/subquery/node")
        .map(Value::take)
        .unwrap_or_default();
    let (inner, names, count) = renamed_items(inner);
    if let Some(slot) = node.pointer_mut("/from_table/subquery/node") {
        *slot = inner;
    }
    let pointer = format!("/{SELECT_ITEMS}/0/replace_list");
    if let Some(slot) = node.pointer_mut(&pointer) {
        let replacements = slot.take();
        *slot = per_member_replacements(replacements, &names);
    }
    (node, count)
}

/// Whether `node` is `SELECT * REPLACE (...) FROM (<subquery>) AS alias` and does nothing else.
fn is_output_wrapper(node: &Value) -> bool {
    let empty = |field: &str| node.get(field).is_none_or(Value::is_null);
    let no_items = |field: &str| {
        node.get(field)
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty)
    };
    let plain = ["where_clause", "having", "qualify", "sample"]
        .into_iter()
        .all(empty)
        && ["modifiers", "group_expressions", "group_sets"]
            .into_iter()
            .all(no_items);
    let star = match node
        .get(SELECT_ITEMS)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
    {
        Some([star]) => star,
        _ => return false,
    };
    let only_replaces = star.get("class").and_then(Value::as_str) == Some("STAR")
        && star
            .get("exclude_list")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
        && star
            .get("rename_list")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty);
    let subquery = node
        .get("from_table")
        .and_then(|table| table.get("type"))
        .and_then(Value::as_str)
        == Some("SUBQUERY");
    plain && only_replaces && subquery
}

/// `node` with its select items that are `any_value` calls renamed, their aliases, and how many.
fn renamed_items(node: Value) -> (Value, Vec<String>, usize) {
    let mut node = node;
    let mut names: Vec<String> = Vec::new();
    let mut count = 0;
    let Some(items) = node.get_mut(SELECT_ITEMS).and_then(Value::as_array_mut) else {
        return (node, names, count);
    };
    for item in items.iter_mut() {
        if !is_member_call(item) {
            continue;
        }
        names.push(
            item.get("alias")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        );
        let (renamed_item, calls) = renamed(item.take());
        *item = renamed_item;
        count += calls;
    }
    (node, names, count)
}

/// `replacements` with each replacement of a column in `names` applied to every listed value.
fn per_member_replacements(replacements: Value, names: &[String]) -> Value {
    let Value::Array(items) = replacements else {
        return replacements;
    };
    let mut applied: Vec<Value> = Vec::with_capacity(items.len());
    for mut replacement in items {
        let key = replacement
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if names.contains(&key)
            && let Some(value) = replacement.get_mut("value")
        {
            *value = per_member(&key, value.take());
        }
        applied.push(replacement);
    }
    Value::Array(applied)
}

/// `list_transform(<column>, lambda <column>: <expression>)`, applying `expression` to each listed value.
fn per_member(column: &str, expression: Value) -> Value {
    let reference =
        json!({"class": "COLUMN_REF", "type": "COLUMN_REF", "alias": "", "column_names": [column]});
    json!({
        "class": "FUNCTION",
        "type": "FUNCTION",
        "alias": "",
        "function_name": "list_transform",
        "schema": "",
        "catalog": "",
        "filter": null,
        "order_bys": {"type": "ORDER_MODIFIER", "orders": []},
        "distinct": false,
        "is_operator": false,
        "export_state": false,
        "arguments": [
            {"name": "", "expression": reference},
            {"name": "", "expression": {
                "class": "LAMBDA",
                "type": "LAMBDA",
                "alias": "",
                "lhs": reference,
                "expr": expression,
                "syntax_type": "LAMBDA_KEYWORD"
            }}
        ],
        "qualified_name": {"path": ["list_transform"]}
    })
}

/// Whether `node` is an `any_value` function call.
fn is_member_call(node: &Value) -> bool {
    node.get("class").and_then(Value::as_str) == Some("FUNCTION")
        && node.get("function_name").and_then(Value::as_str) == Some(MEMBER_FUNCTION)
}

/// `node` with every `any_value` call under it renamed to `list`, and how many.
pub(crate) fn renamed(node: Value) -> (Value, usize) {
    match node {
        Value::Object(fields) => renamed_fields(fields),
        Value::Array(items) => {
            let mut count = 0;
            let mut list: Vec<Value> = Vec::with_capacity(items.len());
            for item in items {
                let (item, calls) = renamed(item);
                count += calls;
                list.push(item);
            }
            (Value::Array(list), count)
        }
        other => (other, 0),
    }
}

/// The object `fields` renamed as `renamed` does, and how many calls it renamed.
fn renamed_fields(fields: Map<String, Value>) -> (Value, usize) {
    let call = fields.get("class").and_then(Value::as_str) == Some("FUNCTION")
        && fields.get("function_name").and_then(Value::as_str) == Some(MEMBER_FUNCTION);
    let mut count = usize::from(call);
    let mut result: Map<String, Value> = Map::new();
    for (name, value) in fields {
        let (value, calls) = renamed(value);
        count += calls;
        result.insert(name, value);
    }
    if call {
        result.insert("function_name".to_owned(), MEMBERS_FUNCTION.into());
        if let Some(path) = result
            .get_mut("qualified_name")
            .and_then(|name| name.get_mut("path"))
        {
            *path = Value::from(vec![MEMBERS_FUNCTION]);
        }
    }
    (Value::Object(result), count)
}

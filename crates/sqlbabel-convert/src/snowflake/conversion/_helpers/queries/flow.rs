//! Bind numbered flow relations to earlier SELECTs. Scalar $n still means a column position.

use serde_json::{Value, json};

use crate::snowflake::conversion::_helpers::support::tree::{
    flag, integer_literal, list, node_kind, unexpected_fields,
};

/// Only pure, bounded integer expressions may move into a CTE: DuckDB can skip an unused column.
fn scalar(node: &Value) -> bool {
    match node_kind(node) {
        Some(("column" | "parameter" | "null", _)) => true,
        Some(("neg", neg)) => integer_literal(&neg["this"]).is_some(),
        Some(("add" | "eq", pair)) => {
            pair["left"].get("column").is_some() && integer_literal(&pair["right"]).is_some()
        }
        _ => integer_literal(node).is_some(),
    }
}

fn source(source: &mut Value, step: usize) -> Option<usize> {
    let table = source.get_mut("table")?.as_object_mut()?;
    if !unexpected_fields(table, &["name", "alias"]).is_empty() {
        return None;
    }
    let name = table.get("name")?.as_object()?;
    if flag(name, "quoted") {
        return None;
    }
    let offset = name["name"]
        .as_str()?
        .strip_prefix('$')?
        .parse::<usize>()
        .ok()?;
    let index = step.checked_sub(offset)?;
    if offset == 0 {
        return None;
    }
    // Do not expose the generated CTE name as a qualifier in the user's SELECT.
    if table.get("alias").is_none_or(Value::is_null) {
        table.insert("alias".into(), Value::Object(name.clone()));
    }
    table.insert("name".into(), json!({"name":format!("FLOW_{index}")}));
    Some(offset)
}

/// A flow's tree nests on the left, but each step counts its inputs backwards from itself.
pub(super) fn query(mut node: &Value) -> Option<Value> {
    let mut steps = Vec::new();
    while let Some(operator) = node.get("operator") {
        if operator.pointer("/operator/identifier/name")?.as_str()? != "->>" {
            return None;
        }
        steps.push(operator.get("expression")?);
        node = operator.get("this")?;
    }
    steps.push(node);
    let last = steps.len().checked_sub(1)?;
    let mut ctes = Vec::new();
    for (step, statement) in steps.into_iter().rev().enumerate() {
        let mut select = statement.get("select")?.as_object()?.clone();
        if !unexpected_fields(
            &select,
            &["expressions", "from", "where_clause", "joins", "order_by"],
        )
        .is_empty()
            || !list(&select, "expressions")
                .iter()
                .all(|item| scalar(item.pointer("/alias/this").unwrap_or(item)))
            || select
                .get("where_clause")
                .filter(|v| !v.is_null())
                .is_some_and(|v| !scalar(&v["this"]))
        {
            return None;
        }
        if let Some(order) = select.get("order_by").and_then(Value::as_object)
            && (step != last
                || !list(order, "expressions")
                    .iter()
                    .all(|item| item["this"].get("column").is_some()))
        {
            return None;
        }
        let mut previous = false;
        if let Some(from) = select.get_mut("from").filter(|v| !v.is_null()) {
            let [input] = from.get_mut("expressions")?.as_array_mut()?.as_mut_slice() else {
                return None;
            };
            if step == 0 {
                for row in input.pointer("/values/expressions")?.as_array()? {
                    for cell in row.get("expressions")?.as_array()? {
                        if !scalar(cell)
                            || !matches!(node_kind(cell)?.0, "literal" | "neg" | "null")
                        {
                            return None;
                        }
                    }
                }
            } else {
                previous = source(input, step)? == 1;
            }
        }
        if let Some(joins) = select.get_mut("joins").and_then(Value::as_array_mut) {
            for join in joins {
                if step != last || join["kind"] != "Cross" {
                    return None;
                }
                previous |= source(join.get_mut("this")?, step)? == 1;
            }
        }
        if step > 0 && !previous {
            return None;
        }
        if step == last {
            select.insert("with".into(), json!({"ctes": ctes}));
            return Some(json!({"select": select}));
        }
        ctes.push(json!({"alias":{"name":format!("FLOW_{step}")},"this":{"select":select}}));
    }
    None
}

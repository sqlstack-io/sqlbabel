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

/// Keep the source alias so the generated CTE name cannot become a qualifier.
fn source(source: &Value, step: usize) -> Option<(Value, bool)> {
    let table = source.get("table")?.as_object()?;
    if !unexpected_fields(table, &["name", "alias"]).is_empty() {
        return None;
    }
    let name = table.get("name")?.as_object()?;
    if flag(name, "quoted") {
        return None;
    }
    let Ok(offset) = name["name"].as_str()?.strip_prefix('$')?.parse::<usize>() else {
        return None;
    };
    let index = step.checked_sub(offset)?;
    let alias = table
        .get("alias")
        .filter(|v| !v.is_null())
        .unwrap_or(&table["name"]);
    let relation = json!({"table":{"name":{"name":format!("FLOW_{index}")},"alias":alias}});
    (offset > 0).then_some((relation, offset == 1))
}

/// A flow's tree nests on the left, but each step counts its inputs backwards from itself.
pub(super) fn query(mut node: &Value) -> Option<Value> {
    let mut steps: Vec<&Value> = Vec::new();
    while let Some(operator) = node.get("operator") {
        let "->>" = operator.pointer("/operator/identifier/name")?.as_str()? else {
            return None;
        };
        steps.push(operator.get("expression")?);
        node = operator.get("this")?;
    }
    steps.push(node);
    let last = steps.len().checked_sub(1)?;
    let mut ctes: Vec<Value> = Vec::new();
    for (step, statement) in steps.into_iter().rev().enumerate() {
        let mut select = statement.get("select")?.as_object()?.clone();
        if let Some(with) = select.get("with").and_then(Value::as_object) {
            if step != 0 || flag(with, "recursive") {
                return None;
            }
            for cte in list(with, "ctes") {
                let body = cte.pointer("/this/select")?.as_object()?;
                if !unexpected_fields(body, &["expressions"]).is_empty()
                    || !list(body, "expressions").iter().all(|item| {
                        integer_literal(item.pointer("/alias/this").unwrap_or(item)).is_some()
                    })
                {
                    return None;
                }
            }
        }
        if !unexpected_fields(
            &select,
            &[
                "expressions",
                "from",
                "where_clause",
                "joins",
                "order_by",
                "with",
            ],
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
                (*input, previous) = source(input, step)?;
            }
        }
        if let Some(joins) = select.get_mut("joins").and_then(Value::as_array_mut) {
            for join in joins {
                if step != last || !matches!(join["kind"].as_str(), Some("Cross")) {
                    return None;
                }
                let (relation, recent) = source(join.get("this")?, step)?;
                join["this"] = relation;
                previous |= recent;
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

//! Operations whose divide by zero BigQuery could miss beside a NULL.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::analysis::constants::HELD_OPERANDS;
use crate::duckdb::conversion::_helpers::expressions::aggregates::aggregate_calls;
use crate::duckdb::conversion::_helpers::expressions::dispatch::{converted, expression};
use crate::duckdb::conversion::_helpers::queries::relations::holds_kind;
use crate::duckdb::conversion::_helpers::support::scope::{Scope, Site};
use crate::duckdb::conversion::constants::UNNOTICED_DIVIDE_DIVERGENCE;
use crate::duckdb::conversion::models::Emitted;

/// `node`, one of whose `operands` can divide by zero while another is NULL. BigQuery answers NULL for an operation on a value it knows to be NULL without working out the others. It cannot see through a row read out of an array, so one holds every operand first. Where it allows no such sub-select the operation stays bare and the difference is logged.
pub(crate) fn worked_out(
    node: &Value,
    (kind, payload): (&str, &Value),
    operands: &[String],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if site.scope.bare_operands
        || aggregate_calls(payload) > 0
        || holds_kind(payload, &["window_function"])
    {
        site.log
            .divergence(UNNOTICED_DIVIDE_DIVERGENCE, &format!("node:{kind}"));
        return converted(node, (kind, payload), site);
    }
    let mut operation = payload.clone();
    let mut held: Vec<(String, Emitted)> = Vec::new();
    for (index, operand) in operands.iter().enumerate() {
        let Some(place) = operation.pointer_mut(operand) else {
            continue;
        };
        let value = expression(place, site)?;
        if value.constant.is_none() {
            let name = format!("o{index}");
            *place = json!({"column": {"name": {"name": name}}});
            held.push((name, value));
        }
    }
    if held.len() < operands.len().min(2) {
        return converted(node, (kind, payload), site);
    }
    let values: Vec<String> = held
        .iter()
        .map(|(name, value)| format!("{} AS {name}", value.sql))
        .collect();
    let mut scope: Scope = site.scope.clone();
    scope.bound.extend(held.into_iter().map(|(name, value)| {
        let read = Emitted {
            sql: name.clone(),
            atomic: true,
            ..value
        };
        (name, read)
    }));
    let inner = Site {
        scope: &scope,
        outputs: false,
        ..site
    };
    let result = expression(&json!({kind: operation}), inner)?;
    Ok(Emitted {
        sql: format!(
            "(SELECT {} FROM UNNEST([STRUCT({})]))",
            result.sql,
            values.join(", ")
        ),
        atomic: true,
        ..result
    })
}

/// The plain operation in `list_transform([{'o0': x, 'o1': y}], lambda pg_held: ...)[1]`, the DuckDB SQL written for a PostgreSQL operation that must notice a divide by zero; `None` for any other node. BigQuery then guards the operation its own way.
pub(crate) fn plain_operation((kind, payload): (&str, &Value)) -> Option<Value> {
    let call = payload.pointer("/this/function")?;
    let lambda = call.pointer("/args/1/lambda")?;
    if kind != "subscript"
        || call["name"] != "list_transform"
        || payload.pointer("/index/literal/value")? != "1"
        || lambda.pointer("/parameters/0/name")? != HELD_OPERANDS
    {
        return None;
    }
    let [row] = call
        .pointer("/args/0/array/expressions")?
        .as_array()?
        .as_slice()
    else {
        return None;
    };
    let fields = row.pointer("/struct/fields")?.as_array()?;
    Some(json!({"paren": {"this": with_operands(&lambda["body"], fields)}}))
}

/// `node` with each `struct_extract(pg_held, 'name')` replaced by the value `fields` holds under that name.
fn with_operands(node: &Value, fields: &[Value]) -> Value {
    if let Some(operand) = held_operand(node, fields) {
        return json!({"paren": {"this": operand}});
    }
    match node {
        Value::Object(parts) => parts
            .iter()
            .map(|(name, part)| (name.clone(), with_operands(part, fields)))
            .collect(),
        Value::Array(items) => items
            .iter()
            .map(|item| with_operands(item, fields))
            .collect(),
        _ => node.clone(),
    }
}

fn held_operand<'a>(node: &Value, fields: &'a [Value]) -> Option<&'a Value> {
    let call = node.get("function")?;
    if call["name"] != "struct_extract"
        || call.pointer("/args/0/column/name/name")? != HELD_OPERANDS
    {
        return None;
    }
    let name = call.pointer("/args/1/literal/value")?;
    fields.iter().find(|field| field[0] == *name)?.get(1)
}

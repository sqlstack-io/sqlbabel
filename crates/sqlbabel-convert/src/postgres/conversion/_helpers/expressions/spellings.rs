//! Spellings PostgreSQL documents for what another tree already says: a call or operator named through `pg_catalog`, and a relation's column read by field selection.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::support::scope::Scope;
use crate::postgres::conversion::_helpers::support::tree::{
    field, identifier, node_kind, refused, understood,
};
use crate::postgres::conversion::constants::CATALOG_SCHEMA;

/// The tree `node` means in its plain spelling, `None` when it has none: `pg_catalog.f(...)` is `f(...)`, as the search path reads `pg_catalog` first; `x OPERATOR(pg_catalog.op) y` is `x op y`; and `(relation).column` is `relation.column` where `relation` names a relation the block reads and no column.
pub(crate) fn plain_spelling(node: &Value, scope: &Scope) -> Result<Option<Value>, Refusal> {
    match node_kind(node) {
        Some(("function", call)) => Ok(catalog_call(call)),
        Some(("operator", operator)) => catalog_operator(operator),
        Some(("dot", dot)) => field_selection(dot, scope),
        _ => Ok(None),
    }
}

/// `pg_catalog.f(...)` as `f(...)`, and `OPERATOR(pg_catalog.op) x` as the prefix operator `op x`.
fn catalog_call(call: &Value) -> Option<Value> {
    let name = call.get("name").and_then(Value::as_str)?;
    let plain = name.strip_prefix(CATALOG_SCHEMA)?.strip_prefix('.')?;
    let mut call = call.as_object()?.clone();
    let prefix = match plain {
        "-" => Some("neg"),
        "+" => Some("pos"),
        "~" => Some("bitwise_not"),
        _ => None,
    };
    if let Some(kind) = prefix {
        let [operand] = call.get("args").and_then(Value::as_array)?.as_slice() else {
            return None;
        };
        return Some(json!({ kind: { "this": operand } }));
    }
    let qualified = call.get("qualified_name").and_then(Value::as_array)?;
    let [schema, function] = qualified.as_slice() else {
        return None;
    };
    if schema.get("name").and_then(Value::as_str) != Some(CATALOG_SCHEMA) {
        return None;
    }
    let function = function.get("name").and_then(Value::as_str)?.to_owned();
    call.remove("qualified_name");
    call.insert("name".to_owned(), Value::String(function));
    Some(json!({ "function": call }))
}

/// `x OPERATOR(pg_catalog.op) y` as the node `x op y` parses to; another operator keeps its node, its name plain.
fn catalog_operator(operator: &Value) -> Result<Option<Value>, Refusal> {
    let payload = understood(operator, "operator", &["this", "operator", "expression"])?;
    let Some(("identifier", name)) = node_kind(field(payload, "operator")) else {
        return Ok(None);
    };
    let name = identifier(name)?;
    let Some(plain) = name
        .strip_prefix(CATALOG_SCHEMA)
        .and_then(|rest| rest.strip_prefix('.'))
    else {
        return Ok(None);
    };
    let (left, right) = (field(payload, "this"), field(payload, "expression"));
    let kind = match plain {
        "+" => "add",
        "-" => "sub",
        "*" => "mul",
        "/" => "div",
        "%" => "mod",
        "=" => "eq",
        "<>" | "!=" => "neq",
        "<" => "lt",
        "<=" => "lte",
        ">" => "gt",
        ">=" => "gte",
        "||" => "concat",
        _ => {
            return Ok(Some(json!({ "operator": {
                "this": left,
                "operator": { "identifier": { "name": plain } },
                "expression": right,
            } })));
        }
    };
    Ok(Some(json!({ kind: { "left": left, "right": right } })))
}

/// `(relation).column` as `relation.column`, where `relation` names a relation the block reads and no column, as PostgreSQL then reads it; a field of a composite value is refused.
fn field_selection(dot: &Value, scope: &Scope) -> Result<Option<Value>, Refusal> {
    let dot = understood(dot, "dot", &["this", "field"])?;
    let not_relation = || {
        refused(
            "dot",
            "no rule selects a field of a composite value".to_owned(),
        )
    };
    let Some(("paren", paren)) = node_kind(field(dot, "this")) else {
        return Err(not_relation());
    };
    let Some(("column", column)) = node_kind(field(understood(paren, "paren", &["this"])?, "this"))
    else {
        return Err(not_relation());
    };
    let column = understood(column, "column", &["name"])?;
    let relation = identifier(field(column, "name"))?;
    let reads = scope.relation.as_deref() == Some(relation.as_str())
        || scope.joined.iter().any(|(name, _)| *name == relation);
    if !reads || scope.columns.iter().any(|(name, _)| *name == relation) {
        return Err(not_relation());
    }
    Ok(Some(json!({ "column": {
        "name": field(dot, "field"),
        "table": { "name": relation, "quoted": false },
    } })))
}

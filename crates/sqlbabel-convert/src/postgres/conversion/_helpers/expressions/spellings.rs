//! Spellings PostgreSQL documents for what another tree already says: a call or operator named through `pg_catalog`, a call naming its arguments, and a relation's column read by field selection.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::support::scope::Scope;
use crate::postgres::conversion::_helpers::support::tree::{
    field, identifier, node_kind, outside, refused, understood,
};
use crate::postgres::conversion::constants::CATALOG_SCHEMA;

/// The tree `node` means in its plain spelling, `None` when it has none: `pg_catalog.f(...)` is `f(...)`, as the search path reads `pg_catalog` first; `f(a => x)` is `f(x)`, its arguments in the order of its parameters; `x OPERATOR(pg_catalog.op) y` is `x op y`; and `(relation).column` is `relation.column` where `relation` names a relation the block reads and no column.
pub(crate) fn plain_spelling(node: &Value, scope: &Scope) -> Result<Option<Value>, Refusal> {
    match node_kind(node) {
        Some(("function", call)) => match catalog_call(call) {
            Some(plain) => Ok(Some(plain)),
            None => positional_call(call),
        },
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

/// Each overload of a built-in function that declares its parameter names, as PostgreSQL 18's `pg_proc` lists them for the functions a rule converts: its name, its parameters without a default, then its parameters with one.
const NAMED_PARAMETERS: &[(&str, &[&str], &[&str])] = &[
    ("array_sort", &["array", "descending"], &[]),
    ("array_sort", &["array", "descending", "nulls_first"], &[]),
    ("json_strip_nulls", &["target"], &["strip_in_arrays"]),
    ("jsonb_strip_nulls", &["target"], &["strip_in_arrays"]),
    ("make_date", &["year", "month", "day"], &[]),
    (
        "make_interval",
        &[],
        &["years", "months", "weeks", "days", "hours", "mins", "secs"],
    ),
    ("make_time", &["hour", "min", "sec"], &[]),
    (
        "make_timestamp",
        &["year", "month", "mday", "hour", "min", "sec"],
        &[],
    ),
    (
        "make_timestamptz",
        &["year", "month", "mday", "hour", "min", "sec"],
        &[],
    ),
    (
        "make_timestamptz",
        &["year", "month", "mday", "hour", "min", "sec", "timezone"],
        &[],
    ),
    ("parse_ident", &["str"], &["strict"]),
    ("regexp_count", &["string", "pattern"], &[]),
    ("regexp_count", &["string", "pattern", "start"], &[]),
    (
        "regexp_count",
        &["string", "pattern", "start", "flags"],
        &[],
    ),
    ("regexp_instr", &["string", "pattern"], &[]),
    ("regexp_instr", &["string", "pattern", "start"], &[]),
    ("regexp_instr", &["string", "pattern", "start", "N"], &[]),
    (
        "regexp_instr",
        &["string", "pattern", "start", "N", "endoption"],
        &[],
    ),
    (
        "regexp_instr",
        &["string", "pattern", "start", "N", "endoption", "flags"],
        &[],
    ),
    (
        "regexp_instr",
        &[
            "string",
            "pattern",
            "start",
            "N",
            "endoption",
            "flags",
            "subexpr",
        ],
        &[],
    ),
    ("regexp_like", &["string", "pattern"], &[]),
    ("regexp_like", &["string", "pattern", "flags"], &[]),
    ("regexp_match", &["string", "pattern"], &[]),
    ("regexp_match", &["string", "pattern", "flags"], &[]),
    ("regexp_matches", &["string", "pattern"], &[]),
    ("regexp_matches", &["string", "pattern", "flags"], &[]),
    ("regexp_replace", &["string", "pattern", "replacement"], &[]),
    (
        "regexp_replace",
        &["string", "pattern", "replacement", "flags"],
        &[],
    ),
    (
        "regexp_replace",
        &["string", "pattern", "replacement", "start"],
        &[],
    ),
    (
        "regexp_replace",
        &["string", "pattern", "replacement", "start", "N"],
        &[],
    ),
    (
        "regexp_replace",
        &["string", "pattern", "replacement", "start", "N", "flags"],
        &[],
    ),
    ("regexp_split_to_array", &["string", "pattern"], &[]),
    (
        "regexp_split_to_array",
        &["string", "pattern", "flags"],
        &[],
    ),
    ("regexp_split_to_table", &["string", "pattern"], &[]),
    (
        "regexp_split_to_table",
        &["string", "pattern", "flags"],
        &[],
    ),
    ("regexp_substr", &["string", "pattern"], &[]),
    ("regexp_substr", &["string", "pattern", "start"], &[]),
    ("regexp_substr", &["string", "pattern", "start", "N"], &[]),
    (
        "regexp_substr",
        &["string", "pattern", "start", "N", "flags"],
        &[],
    ),
    (
        "regexp_substr",
        &["string", "pattern", "start", "N", "flags", "subexpr"],
        &[],
    ),
];

/// `f(x, b => y)` as `f(x, y)`: PostgreSQL places each named argument at its parameter and calls the one overload whose parameters the arguments fill. A parameter left out before a later one takes its default; only `make_interval` declares defaults before its last parameter, each the integer 0. `None` when no argument is named.
fn positional_call(call: &Value) -> Result<Option<Value>, Refusal> {
    let Some(args) = call.get("args").and_then(Value::as_array) else {
        return Ok(None);
    };
    let named_at = |arg: &Value| matches!(node_kind(arg), Some(("named_argument", _)));
    let Some(first_named) = args.iter().position(named_at) else {
        return Ok(None);
    };
    let (positional, named) = args.split_at(first_named);
    let mut values = Vec::with_capacity(named.len());
    for arg in named {
        let Some(("named_argument", named)) = node_kind(arg) else {
            return Err(outside(
                "named_argument",
                "a positional argument cannot follow a named one".to_owned(),
            ));
        };
        let named = understood(named, "named_argument", &["name", "separator", "value"])?;
        let name = identifier(field(named, "name"))?;
        if values.iter().any(|(seen, _)| *seen == name) {
            return Err(outside(
                "named_argument",
                format!("the argument name {name} is used more than once"),
            ));
        }
        values.push((name, field(named, "value")));
    }
    let name = match call.get("qualified_name") {
        None => call.get("name").and_then(Value::as_str),
        Some(_) => None,
    };
    let Some(name) = name.filter(|name| NAMED_PARAMETERS.iter().any(|(f, _, _)| f == name)) else {
        return Err(refused(
            "named_argument",
            "no rule knows the parameter names of this function".to_owned(),
        ));
    };
    let mut fits = NAMED_PARAMETERS
        .iter()
        .filter(|(function, _, _)| *function == name)
        .filter_map(|(_, required, defaulted)| placed(positional, &values, required, defaulted));
    let (Some(args), None) = (fits.next(), fits.next()) else {
        return Err(outside(
            "named_argument",
            format!("no single overload of {name} takes these arguments"),
        ));
    };
    let mut call = call.as_object().cloned().unwrap_or_default();
    call.insert("args".to_owned(), Value::Array(args));
    Ok(Some(json!({ "function": call })))
}

/// The arguments in parameter order when `positional`, then `named`, fill this overload: no name outside its parameters or on a positional one, every parameter without a default given, and each one left out before the last given filled with 0.
fn placed(
    positional: &[Value],
    named: &[(String, &Value)],
    required: &[&str],
    defaulted: &[&str],
) -> Option<Vec<Value>> {
    let parameters: Vec<&str> = required.iter().chain(defaulted).copied().collect();
    let mut slots: Vec<Option<Value>> = vec![None; parameters.len()];
    if positional.len() > parameters.len() {
        return None;
    }
    for (slot, value) in slots.iter_mut().zip(positional) {
        *slot = Some(value.clone());
    }
    for (name, value) in named {
        let at = parameters.iter().position(|parameter| parameter == name)?;
        if slots[at].is_some() {
            return None;
        }
        slots[at] = Some((*value).clone());
    }
    if slots[..required.len()].iter().any(Option::is_none) {
        return None;
    }
    let given = slots
        .iter()
        .rposition(Option::is_some)
        .map_or(0, |last| last + 1);
    let zero = json!({ "literal": { "literal_type": "number", "value": "0" } });
    Some(
        slots
            .into_iter()
            .take(given)
            .map(|slot| slot.unwrap_or_else(|| zero.clone()))
            .collect(),
    )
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

//! Reading the serialised DuckDB tree: node kinds, payload fields and refusals.

use serde_json::{Map, Value};
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::main::unresolved::unresolved;
use sqlbabel_diagnostics::refusals::models::Refusal;

/// Fields that only record how the source was spelled or where it was.
pub(crate) const COSMETIC_FIELDS: &[&str] = &[
    "span",
    "keyword_span",
    "comma_spans",
    "alias_spans",
    "item_spans",
    "select_span",
    "list_head_span",
    "distinct_span",
    "row_limit_span",
    "trailing_comments",
    "comments",
    "leading_comments",
    "pre_alias_comments",
    "post_select_comments",
    "left_comments",
    "operator_comments",
    "right_comments",
    "inferred_type",
    "alias_explicit_as",
    "alias_keyword",
    "alias_first",
    "explicit_asc",
    "double_colon_syntax",
    "integer_spelling",
    "written_as",
    "source_dialect",
];

pub(crate) type Payload = Map<String, Value>;

/// The kind and payload of a one-key node such as `{"add": {...}}`.
pub(crate) fn node_kind(node: &Value) -> Option<(&str, &Value)> {
    let object = node.as_object()?;
    match object.len() {
        1 => object
            .iter()
            .next()
            .map(|(kind, payload)| (kind.as_str(), payload)),
        _ => None,
    }
}

/// Whether a field holds its empty default.
fn is_inert(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        Value::String(text) => text.is_empty(),
        Value::Number(number) => number.as_u64() == Some(0),
        Value::Bool(true) => false,
    }
}

/// The payload as an object whose fields are all `understood`, cosmetic or empty; else a refusal.
pub(crate) fn understood<'a>(
    payload: &'a Value,
    kind: &str,
    understood: &[&str],
) -> Result<&'a Payload, Refusal> {
    let Some(object) = payload.as_object() else {
        return Err(refused(kind, format!("the {kind} node has no fields")));
    };
    if matches!(kind, "update") {
        crate::analysis::main::plain_assignments::plain_assignments(list(object, "set"))?;
    }
    if matches!(kind, "cte")
        && !understood.contains(&"key_items")
        && list(object, "key_items")
            .iter()
            .any(|item| item.get("function").is_some())
    {
        return Err(refused(
            "using_key_aggregate",
            "USING KEY combines recursive rows by key with a payload aggregate".to_owned(),
        ));
    }
    let unexpected: Vec<&str> = object
        .iter()
        .filter(|(field, value)| {
            !understood.contains(&field.as_str())
                && !COSMETIC_FIELDS.contains(&field.as_str())
                && !is_inert(value)
        })
        .map(|(field, _)| field.as_str())
        .collect();
    match unexpected.is_empty() {
        true => Ok(object),
        false => Err(refused(
            kind,
            format!(
                "no rule handles `{}` set on {kind}",
                unexpected.join("`, `")
            ),
        )),
    }
}

/// A missing-rule refusal of the node `kind`.
pub(crate) fn refused(kind: &str, reason: String) -> Refusal {
    missing(Construct::new(ConstructFamily::Node, kind), reason)
}

/// A refusal of the node `kind` whose rule covers it, for operands outside the rule's types.
pub(crate) fn outside(kind: &str, reason: String) -> Refusal {
    outside_conditions(Construct::new(ConstructFamily::Node, kind), reason)
}

/// The refusal of the node `kind` for a name that resolves to nothing.
pub(crate) fn unresolved_node(kind: &str, reason: String) -> Refusal {
    Refusal {
        construct: Some(Construct::new(ConstructFamily::Node, kind)),
        ..unresolved(reason)
    }
}

/// A missing-rule refusal of the function `name`, keyed by its upper-case name as the parsed call is.
pub(crate) fn refused_function(name: &str, reason: String) -> Refusal {
    missing(
        Construct::new(ConstructFamily::Function, name.to_ascii_uppercase()),
        reason,
    )
}

/// A refusal of the function `name` whose rule covers it, for arguments outside the rule's types, keyed by its upper-case name as the parsed call is.
pub(crate) fn outside_function(name: &str, reason: String) -> Refusal {
    outside_conditions(
        Construct::new(ConstructFamily::Function, name.to_ascii_uppercase()),
        reason,
    )
}

/// A field's value, `Null` when absent.
pub(crate) fn field<'a>(payload: &'a Payload, name: &str) -> &'a Value {
    payload.get(name).unwrap_or(&Value::Null)
}

/// A list field's items, none when absent.
pub(crate) fn list<'a>(payload: &'a Payload, name: &str) -> &'a [Value] {
    payload
        .get(name)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Whether a boolean field is set.
pub(crate) fn flag(payload: &Payload, name: &str) -> bool {
    payload.get(name).and_then(Value::as_bool) == Some(true)
}

/// An identifier's name as written; quoted or not, DuckDB compares names without case.
pub(crate) fn identifier(node: &Value) -> Result<String, Refusal> {
    let payload = understood(node, "identifier", &["name", "quoted"])?;
    match field(payload, "name").as_str() {
        Some(name) => Ok(name.to_owned()),
        None => Err(refused(
            "identifier",
            "the identifier has no name".to_owned(),
        )),
    }
}

/// The name of an unqualified column without modifiers.
pub(crate) fn bare_column(node: &Value) -> Option<String> {
    let Ok(column) = understood(node.get("column")?, "column", &["name"]) else {
        return None;
    };
    let Ok(name) = identifier(field(column, "name")) else {
        return None;
    };
    Some(name)
}

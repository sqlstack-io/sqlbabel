//! Reading the serialised Databricks tree: node kinds, payload fields and refusals.

use serde_json::{Map, Value};
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::main::unresolved::unresolved;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::constants::{CONCAT_NAME, FUNCTION_KIND};

/// Fields that only record how the source was spelled or where it was.
const COSMETIC_FIELDS: &[&str] = &[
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

/// A missing-rule refusal of the spelling `name`, such as a TIME literal's text.
pub(crate) fn refused_syntax(name: &str, reason: String) -> Refusal {
    missing(Construct::new(ConstructFamily::Syntax, name), reason)
}

/// A missing-rule refusal of the function `name`.
pub(crate) fn refused_function(name: &str, reason: String) -> Refusal {
    missing(Construct::new(ConstructFamily::Function, name), reason)
}

/// A refusal of the function `name` whose rule covers it, for arguments outside the rule's types.
pub(crate) fn outside_function(name: &str, reason: String) -> Refusal {
    outside_conditions(Construct::new(ConstructFamily::Function, name), reason)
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

/// An identifier's name as written; quoted or not, Databricks compares names without case.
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

/// The value of a string of ASCII digits, `None` when it is empty, holds another byte or overflows.
pub(crate) fn digits_value(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.bytes().try_fold(0u64, |value, byte| {
        value.checked_mul(10)?.checked_add(u64::from(byte - b'0'))
    })
}

/// The text of a string literal node, `None` for any other node.
pub(crate) fn string_literal(node: &Value) -> Option<&str> {
    let (kind, literal) = node_kind(node)?;
    match (kind, literal.get("literal_type").and_then(Value::as_str)) {
        ("literal", Some("string")) => literal.get("value").and_then(Value::as_str),
        _ => None,
    }
}

/// The text a constant string expression spells: a string literal, or `||` or CONCAT of such texts; `None` for any other node.
pub(crate) fn constant_text(node: &Value) -> Option<String> {
    if let Some(text) = string_literal(node) {
        return Some(text.to_owned());
    }
    let (kind, payload) = node_kind(node)?;
    let parts: Vec<&Value> = match kind {
        "concat" => vec![payload.get("left")?, payload.get("right")?],
        FUNCTION_KIND
            if payload
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| name.eq_ignore_ascii_case(CONCAT_NAME)) =>
        {
            payload.get("args")?.as_array()?.iter().collect()
        }
        _ => return None,
    };
    let texts: Vec<String> = parts
        .into_iter()
        .map(constant_text)
        .collect::<Option<_>>()?;
    Some(texts.concat())
}

/// The names `IDENTIFIER('...')` reads from its text: dot-separated parts, plain or between backticks with a doubled backtick for one; `None` for other text.
pub(crate) fn identifier_parts(text: &str) -> Option<Vec<String>> {
    let mut parts: Vec<String> = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        let mut part = String::new();
        if chars.peek() == Some(&'`') {
            chars.next();
            loop {
                match chars.next()? {
                    '`' if chars.peek() == Some(&'`') => {
                        chars.next();
                        part.push('`');
                    }
                    '`' => break,
                    character => part.push(character),
                }
            }
        } else {
            while let Some(character) = chars.next_if(|character| *character != '.') {
                if !(character.is_ascii_alphanumeric() || character == '_') {
                    return None;
                }
                part.push(character);
            }
        }
        if part.is_empty() {
            return None;
        }
        parts.push(part);
        match chars.next() {
            None => return Some(parts),
            Some('.') => {}
            Some(_) => return None,
        }
    }
}

/// A DuckDB identifier for `name`, quoted so any spelling reads as written.
pub(crate) fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

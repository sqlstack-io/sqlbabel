//! Enum types the script created: `enum_first`, `enum_last` and `enum_range` cast to `text` or `text[]`, folded to the labels the catalog holds, and values of the type, held as their label's position and the label: a label cast to the type, a NULL of it, comparisons and the cast to text.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{Payload, field, refused};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

use crate::postgres::conversion::_helpers::effects::catalog::Catalog;
use crate::postgres::conversion::_helpers::expressions::arrays::labels_text;
use crate::postgres::conversion::_helpers::support::tree::refused_function;
use crate::postgres::conversion::constants::{
    ARRAY_TYPE, CUSTOM_TYPE, ENUM_FUNCTIONS, ENUM_ID, ENUM_INPUT_ERROR, ENUM_LABELS, ENUM_VALUE,
    STRING_LITERAL, TEXT_TYPE,
};

/// What an enum function gives: one label, or the labels of a range in order.
enum Folded {
    Label(String),
    Labels(Vec<String>),
}

/// `node` with each enum function cast to `text` or `text[]` replaced by that cast of its labels' text; a call anywhere else is left for the function rules, which refuse it.
pub(crate) fn fold_enum_calls(node: &Value, catalog: &Catalog) -> Result<Value, Refusal> {
    match node {
        Value::Object(fields) => {
            if let Some(cast) = fields.get("cast").and_then(Value::as_object)
                && let Some(function) = cast
                    .get("this")
                    .and_then(|this| this.get("function"))
                    .and_then(Value::as_object)
                && let Some(name) = enum_function(function)
            {
                let args = function
                    .get("args")
                    .and_then(Value::as_array)
                    .map_or(&[][..], Vec::as_slice);
                let text = match (target(cast.get("to")), folded(name, args, catalog)?) {
                    (Some(false), Folded::Label(label)) => label,
                    (Some(_), Folded::Labels(labels)) => labels_text(&labels),
                    _ => {
                        return Err(refused_function(
                            name,
                            format!("{name} converts only cast to text, or for a range to text[]"),
                        ));
                    }
                };
                let mut cast = cast.clone();
                cast.insert(
                    "this".to_owned(),
                    json!({"literal": {"literal_type": "string", "value": text}}),
                );
                let mut fields = fields.clone();
                fields.insert("cast".to_owned(), Value::Object(cast));
                return Ok(Value::Object(fields));
            }
            fields
                .iter()
                .map(|(key, value)| Ok((key.clone(), fold_enum_calls(value, catalog)?)))
                .collect::<Result<serde_json::Map<String, Value>, Refusal>>()
                .map(Value::Object)
        }
        Value::Array(items) => items
            .iter()
            .map(|item| fold_enum_calls(item, catalog))
            .collect::<Result<Vec<Value>, Refusal>>()
            .map(Value::Array),
        other => Ok(other.clone()),
    }
}

/// The enum function a function node calls, unquoted.
fn enum_function(function: &serde_json::Map<String, Value>) -> Option<&'static str> {
    let name = function.get("name").and_then(Value::as_str)?;
    match function.get("quoted").and_then(Value::as_bool) {
        Some(true) => None,
        _ => ENUM_FUNCTIONS
            .iter()
            .find(|known| known.eq_ignore_ascii_case(name))
            .copied(),
    }
}

/// Whether a cast's target is `text[]` (`Some(true)`) or `text` (`Some(false)`); `None` for any other.
fn target(to: Option<&Value>) -> Option<bool> {
    let to = to?;
    let data_type = to.get("data_type").and_then(Value::as_str)?;
    if data_type == TEXT_TYPE {
        return Some(false);
    }
    let element = to.get("element_type")?.get("data_type")?.as_str()?;
    (data_type == ARRAY_TYPE && element == TEXT_TYPE).then_some(true)
}

/// The labels `name` gives for `args`, each argument a NULL or a label cast to an enum type the script created; refused where PostgreSQL raises or no type is named.
fn folded(name: &str, args: &[Value], catalog: &Catalog) -> Result<Folded, Refusal> {
    let refusal = |why: &str| refused_function(name, why.to_owned());
    let read: Vec<(Option<&Vec<String>>, Option<usize>)> = args
        .iter()
        .map(|argument| enum_argument(argument, catalog))
        .collect::<Option<_>>()
        .ok_or_else(|| {
            refusal("an argument is no NULL or label cast to an enum type the script created")
        })?;
    let types: Vec<&Vec<String>> = read.iter().filter_map(|(labels, _)| *labels).collect();
    let labels = match types[..] {
        [labels] => labels,
        [first, second] if std::ptr::eq(first, second) => first,
        [] => {
            return Err(refusal(
                "PostgreSQL cannot tell the enum type of NULL alone",
            ));
        }
        _ => return Err(refusal("PostgreSQL refuses bounds of two enum types")),
    };
    if labels.is_empty() {
        return Err(refusal("no rule converts an enum type with no labels"));
    }
    match (name, &read[..]) {
        ("enum_first", [_]) => Ok(Folded::Label(labels[0].clone())),
        ("enum_last", [_]) => Ok(Folded::Label(labels[labels.len() - 1].clone())),
        ("enum_range", [_]) => Ok(Folded::Labels(labels.clone())),
        ("enum_range", [(_, lower), (_, upper)]) => {
            let (lower, upper) = (lower.unwrap_or(0), upper.unwrap_or(labels.len() - 1));
            Ok(Folded::Labels(match lower <= upper {
                true => labels[lower..=upper].to_vec(),
                false => Vec::new(),
            }))
        }
        _ => Err(refusal(&format!(
            "PostgreSQL has no {name} of {} arguments",
            args.len()
        ))),
    }
}

/// An enum function's argument: a bare NULL, with no type, or a NULL or label cast to an enum type the script created, with that type's labels and the label's position; `None` for any other, and for a label the type lacks, which PostgreSQL refuses.
fn enum_argument<'a>(
    argument: &Value,
    catalog: &'a Catalog,
) -> Option<(Option<&'a Vec<String>>, Option<usize>)> {
    if argument.get("null").is_some() {
        return Some((None, None));
    }
    let cast = argument.get("cast")?;
    let to = cast.get("to")?;
    if to.get("data_type")?.as_str()? != CUSTOM_TYPE {
        return None;
    }
    let type_name = to.get("name")?.as_str()?;
    let (_, labels) = catalog.types.iter().find(|(name, _)| name == type_name)?;
    let this = cast.get("this")?;
    if this.get("null").is_some() {
        return Some((Some(labels), None));
    }
    let literal = this.get("literal")?;
    if literal.get("literal_type")?.as_str()? != STRING_LITERAL {
        return None;
    }
    let text = literal.get("value")?.as_str()?;
    let position = labels.iter().position(|label| label == text)?;
    Some((Some(labels), Some(position)))
}

/// `node` with each cast to an enum type the script created marked with the type's place among them and its labels, which the cast's rule reads; refused past 256 types.
pub(crate) fn mark_enum_casts(node: &Value, catalog: &Catalog) -> Result<Value, Refusal> {
    match node {
        Value::Object(fields) => {
            let mut marked = serde_json::Map::new();
            for (key, value) in fields {
                marked.insert(key.clone(), mark_enum_casts(value, catalog)?);
            }
            if let Some(Value::Object(cast)) = marked.get_mut("cast")
                && let Some(Value::Object(to)) = cast.get_mut("to")
                && to.get("data_type").and_then(Value::as_str) == Some(CUSTOM_TYPE)
                && let Some(name) = to.get("name").and_then(Value::as_str)
                && let Some(id) = catalog
                    .types
                    .iter()
                    .position(|(type_name, _)| type_name == name)
            {
                let id = u8::try_from(id).map_err(|_| {
                    refused(
                        "cast",
                        "no rule tells apart more than 256 enum types".to_owned(),
                    )
                })?;
                to.insert(ENUM_ID.to_owned(), json!(id));
                to.insert(
                    ENUM_LABELS.to_owned(),
                    json!(catalog.types[usize::from(id)].1),
                );
            }
            Ok(Value::Object(marked))
        }
        Value::Array(items) => items
            .iter()
            .map(|item| mark_enum_casts(item, catalog))
            .collect::<Result<Vec<Value>, Refusal>>()
            .map(Value::Array),
        other => Ok(other.clone()),
    }
}

/// `CAST(x AS e)` to an enum type the catalog pass marked: a label literal folded to its value, or raising as PostgreSQL does for text that is no label; a NULL of the type; a value of the type kept. `None` for any other target.
pub(crate) fn enum_cast(cast: &Payload, site: Site<'_>) -> Option<Result<Emitted, Refusal>> {
    let to = field(cast, "to");
    let id = match u8::try_from(to.get(ENUM_ID)?.as_u64()?) {
        Ok(id) => id,
        Err(_) => return None,
    };
    let labels: Vec<&str> = to
        .get(ENUM_LABELS)?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let name = to.get("name")?.as_str()?;
    let data_type = PostgresType::Enum { id };
    let converted = || -> Result<Emitted, Refusal> {
        let source = expression(field(cast, "this"), site)?;
        let sql = match (&source.literal, source.data_type) {
            (Some(Literal::Text(text)), _) => match labels.iter().position(|label| label == text) {
                Some(index) => {
                    format!(
                        "{{'position': {}, 'label': {}}}",
                        index + 1,
                        quoted_text(text)
                    )
                }
                None => format!(
                    "CAST(error({}) AS {ENUM_VALUE})",
                    rejected(&format!("{ENUM_INPUT_ERROR} {name}: \"{text}\""))
                ),
            },
            (_, PostgresType::Null) => format!("CAST(NULL AS {ENUM_VALUE})"),
            (_, from) if from == data_type => source.sql,
            (_, from) => {
                return Err(refused(
                    "cast",
                    format!("no rule casts {} to the enum type {name}", from.name()),
                ));
            }
        };
        Ok(typed(sql, data_type))
    };
    Some(converted())
}

/// An enum value cast to `text` or `varchar`: its label.
pub(crate) fn enum_label(value: &Emitted, target: PostgresType) -> Option<Emitted> {
    match (value.data_type, target) {
        (PostgresType::Enum { .. }, PostgresType::Text | PostgresType::Varchar) => {
            Some(typed(format!("{}['label']", value.sql), target))
        }
        _ => None,
    }
}

/// Whether `node` is a cast the catalog pass marked of NULL or of one of the type's labels, which converts to a constant without raising.
pub(crate) fn enum_constant(node: &Value) -> bool {
    let Some(cast) = node.get("cast") else {
        return false;
    };
    let (Some(labels), Some(this)) = (
        cast.get("to")
            .and_then(|to| to.get(ENUM_LABELS))
            .and_then(Value::as_array),
        cast.get("this"),
    ) else {
        return false;
    };
    this.get("null").is_some()
        || this
            .get("literal")
            .filter(|literal| {
                literal.get("literal_type").and_then(Value::as_str) == Some(STRING_LITERAL)
            })
            .and_then(|literal| literal.get("value"))
            .is_some_and(|value| labels.contains(value))
}

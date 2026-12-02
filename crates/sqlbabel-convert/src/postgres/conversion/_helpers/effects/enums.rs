//! `enum_first`, `enum_last` and `enum_range` over an enum type the script created, cast to `text` or `text[]`: folded to the labels the catalog holds, as no rule gives DuckDB a value of the type itself.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::Catalog;
use crate::postgres::conversion::_helpers::support::tree::refused_function;
use crate::postgres::conversion::constants::{
    ARRAY_SPECIAL_CHARACTERS, ARRAY_TYPE, CUSTOM_TYPE, ENUM_FUNCTIONS, NULL_ELEMENT,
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
                    (Some(_), Folded::Labels(labels)) => array_text(&labels),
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

/// Whether `character` makes `array_out` quote the element holding it.
fn array_special(character: char) -> bool {
    ARRAY_SPECIAL_CHARACTERS.contains(&character)
}

/// PostgreSQL's text of an array of labels, as `array_out` writes it: an element quoted when empty, when it spells NULL, or when it holds a brace, quote, comma, backslash or white space, with each quote and backslash escaped.
fn array_text(labels: &[String]) -> String {
    let elements: Vec<String> = labels
        .iter()
        .map(|label| {
            let quoted = label.is_empty()
                || label.eq_ignore_ascii_case(NULL_ELEMENT)
                || label.chars().any(array_special);
            match quoted {
                true => format!("\"{}\"", label.replace('\\', "\\\\").replace('"', "\\\"")),
                false => label.clone(),
            }
        })
        .collect();
    format!("{{{}}}", elements.join(","))
}

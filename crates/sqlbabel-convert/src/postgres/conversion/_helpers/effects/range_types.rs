//! Range types a script created over `float8` or `integer`: `CREATE TYPE name AS RANGE (subtype = ...)`, held in the catalog, and each cast to one and call of its constructor, which the catalog pass marks with the type so the cast reads its text as the type's range and the call builds one.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::Catalog;
use crate::postgres::conversion::_helpers::support::tree::refused;
use crate::postgres::conversion::constants::{CUSTOM_TYPE, RANGE_TYPE};
use crate::postgres::conversion::models::Subtype;

/// The subtype of a range type the script created from its `subtype` and `subtype_diff`: `float8` with `float8mi`, or `integer` with `int4mi`, each difference optional. Refused for any other subtype or option, and for an option named twice, which PostgreSQL rejects.
pub(crate) fn created_subtype(properties: &[Value], id: u8) -> Result<Subtype, Refusal> {
    let refusal = |reason: String| refused("create_object", reason);
    let mut subtype: Option<Subtype> = None;
    let mut difference: Option<String> = None;
    for property in properties {
        let key = property
            .get("name")
            .and_then(|name| name.get("name"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let value = property
            .get("value")
            .and_then(|value| value.get("data_type"));
        let kind = value
            .and_then(|value| value.get("data_type"))
            .and_then(Value::as_str);
        match (key.as_str(), kind) {
            ("subtype", Some("double")) if subtype.is_none() => {
                subtype = Some(Subtype::Float { id });
            }
            ("subtype", Some("int")) if subtype.is_none() => {
                subtype = Some(Subtype::Integer { id });
            }
            ("subtype_diff", Some(CUSTOM_TYPE)) if difference.is_none() => {
                difference = value
                    .and_then(|value| value.get("name"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            _ => {
                return Err(refusal(format!(
                    "no rule converts the range type option {key} as written, past a float8 or integer subtype and its difference function"
                )));
            }
        }
    }
    let Some(subtype) = subtype else {
        return Err(refusal(
            "PostgreSQL requires a range type's subtype, and raises an error DuckDB does not give"
                .to_owned(),
        ));
    };
    let expected = match subtype {
        Subtype::Float { .. } => "float8mi",
        _ => "int4mi",
    };
    match difference {
        Some(name) if name != expected => Err(refusal(format!(
            "no rule converts the subtype difference function {name}, which PostgreSQL checks against the subtype"
        ))),
        _ => Ok(subtype),
    }
}

/// The multirange type PostgreSQL creates beside the range type `name`: `range` in its name becomes `multirange`, else `_multirange` follows it.
pub(crate) fn multirange_name(name: &str) -> String {
    match name.find("range") {
        Some(at) => format!("{}multi{}", &name[..at], &name[at..]),
        None => format!("{name}_multirange"),
    }
}

/// `node` with each cast to a range type the script created, and each call of its constructor, marked with its subtype, which typing and the call read.
pub(crate) fn mark_range_casts(node: &Value, catalog: &Catalog) -> Value {
    match node {
        Value::Object(fields) => {
            let mut marked = serde_json::Map::new();
            for (key, value) in fields {
                marked.insert(key.clone(), mark_range_casts(value, catalog));
            }
            let target = match marked.get_mut("cast") {
                Some(Value::Object(cast)) => match cast.get_mut("to") {
                    Some(Value::Object(to))
                        if to.get("data_type").and_then(Value::as_str) == Some(CUSTOM_TYPE) =>
                    {
                        Some(to)
                    }
                    _ => None,
                },
                _ => match marked.get_mut("function") {
                    Some(Value::Object(call)) => Some(call),
                    _ => None,
                },
            };
            if let Some(target) = target
                && let Some(name) = target.get("name").and_then(Value::as_str)
                && let Some((_, subtype)) = catalog.ranges.iter().find(|(known, _)| known == name)
                && let Some(mark) = mark(*subtype)
            {
                target.insert(RANGE_TYPE.to_owned(), mark);
            }
            Value::Object(marked)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| mark_range_casts(item, catalog))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The mark of a range type the script created: its subtype and its place among them.
fn mark(subtype: Subtype) -> Option<Value> {
    let (over, id) = match subtype {
        Subtype::Float { id } => ("float8", id),
        Subtype::Integer { id } => ("integer", id),
        _ => return None,
    };
    Some(json!({ "over": over, "id": id }))
}

/// The subtype of the range type a marked cast or call names.
pub(crate) fn marked_subtype(mark: &Value) -> Option<Subtype> {
    let id = match u8::try_from(mark.get("id")?.as_u64()?) {
        Ok(id) => id,
        Err(_) => return None,
    };
    match mark.get("over")?.as_str()? {
        "float8" => Some(Subtype::Float { id }),
        "integer" => Some(Subtype::Integer { id }),
        _ => None,
    }
}

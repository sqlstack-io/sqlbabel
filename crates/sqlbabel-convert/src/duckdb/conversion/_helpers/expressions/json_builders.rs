//! DuckDB's JSON builders, `to_json`, `json_quote`, `json_array`, `json_object`, `array_to_json` and `row_to_json`, written as the JSON text DuckDB writes: minified, keys in the order given, each value as DuckDB prints it.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::json::{Read, json_read};
use crate::duckdb::conversion::_helpers::expressions::json_numbers::{json_double_sql, json_text};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::duckdb::conversion::constants::{
    DOUBLE_TEXT_DIVERGENCE, JSON_CONTROL_LIMIT, JSON_NULL_KEY_ERROR, JSON_RULE,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// The JSON builder `name` of converted arguments; `None` when `name` is none of these.
pub(crate) fn json_builder(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let converted = match name {
        "to_json" | "json_quote" => match args {
            [x] => single(name, x, site),
            _ => Err(arity(name, args.len())),
        },
        "json_array" => array(name, args, site),
        "json_object" => object(name, args, site),
        "array_to_json" => match args {
            [x] => listed(name, x, site),
            _ => Err(arity(name, args.len())),
        },
        "row_to_json" => match args {
            [x] => row(name, x, site),
            _ => Err(arity(name, args.len())),
        },
        _ => return None,
    };
    Some(converted)
}

/// A value as JSON text, NULL where it is NULL.
fn single(name: &str, x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(JSON_RULE);
    if let Some(Constant::Null) = x.constant {
        return Ok(constant(Constant::Null, DuckdbType::Json));
    }
    Ok(computed(element(name, x, site)?, DuckdbType::Json, true))
}

/// `json_array(a, b, ...)`: `[a,b,...]`, a NULL argument written `null`.
fn array(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(JSON_RULE);
    let elements = args
        .iter()
        .map(|x| member(name, x, site))
        .collect::<Result<Vec<_>, Refusal>>()?;
    Ok(joined("[", &elements, "]"))
}

/// `json_object(k1, v1, ...)`: `{"k1":v1,...}` with every key as given, duplicates kept; keys must be text, as DuckDB requires.
fn object(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(JSON_RULE);
    if args.len() % 2 == 1 {
        return Err(arity(name, args.len()));
    }
    let mut members: Vec<String> = Vec::new();
    for pair in args.chunks(2) {
        let [key, value] = pair else {
            return Err(arity(name, args.len()));
        };
        if key.data_type != DuckdbType::Varchar {
            return Err(outside_function(
                name,
                "DuckDB rejects json_object keys other than VARCHAR".to_owned(),
            ));
        }
        let key = key_member(name, key, JSON_NULL_KEY_ERROR, site)?;
        let value = member(name, value, site)?;
        members.push(format!("{key}, ':', {value}"));
    }
    Ok(joined("{", &members, "}"))
}

/// `array_to_json(list)`: the list's elements as a JSON array; NULL where the list is.
fn listed(name: &str, x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(JSON_RULE);
    let element_type = match x.data_type {
        DuckdbType::List(element) | DuckdbType::Array { element, .. } => element.get(),
        _ => {
            return Err(outside_function(
                name,
                "array_to_json takes a list".to_owned(),
            ));
        }
    };
    if let Some(Constant::Null) = x.constant {
        return Ok(constant(Constant::Null, DuckdbType::Json));
    }
    let item = computed("e".to_owned(), element_type, true);
    let written = element(name, &item, site)?;
    Ok(computed(
        format!(
            "IF({0} IS NULL, NULL, CONCAT('[', ARRAY_TO_STRING(ARRAY(SELECT IFNULL({written}, 'null') FROM UNNEST({0}) AS e WITH OFFSET AS o ORDER BY o), ','), ']'))",
            x.sql
        ),
        DuckdbType::Json,
        true,
    ))
}

/// `row_to_json(struct)` of a STRUCT whose fields conversion knows: `{"field":value,...}`.
fn row(name: &str, x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(JSON_RULE);
    if x.data_type != DuckdbType::Struct
        || x.fields.is_empty()
        || x.fields.iter().any(|field| field.name.is_empty())
    {
        return Err(outside_function(
            name,
            "no rule converts row_to_json of other than a STRUCT built in the query with named fields".to_owned(),
        ));
    }
    let members = x
        .fields
        .iter()
        .map(|field| {
            let value = computed(field.sql.clone(), field.data_type, true);
            Ok(format!(
                "{}, ':', {}",
                string_literal(&json_string(&field.name)),
                member(name, &value, site)?
            ))
        })
        .collect::<Result<Vec<_>, Refusal>>()?;
    let built = joined("{", &members, "}");
    Ok(match x.constant {
        Some(_) => built,
        None => computed(
            format!("IF({} IS NULL, NULL, {})", x.sql, built.sql),
            DuckdbType::Json,
            true,
        ),
    })
}

/// `parts` joined with commas between `open` and `close`.
fn joined(open: &str, parts: &[String], close: &str) -> Emitted {
    let mut pieces = vec![string_literal(open)];
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            pieces.push("','".to_owned());
        }
        pieces.push(part.clone());
    }
    pieces.push(string_literal(close));
    computed(
        format!("CONCAT({})", pieces.join(", ")),
        DuckdbType::Json,
        true,
    )
}

/// A value inside an array or object: its JSON text, `null` where it is NULL.
pub(crate) fn member(name: &str, x: &Emitted, site: Site<'_>) -> Result<String, Refusal> {
    match &x.constant {
        Some(Constant::Null) => Ok(string_literal("null")),
        Some(Constant::Text(text)) if x.data_type == DuckdbType::Varchar => {
            Ok(string_literal(&json_string(text)))
        }
        Some(Constant::Int(value)) => Ok(string_literal(&value.to_string())),
        _ => Ok(format!("IFNULL({}, 'null')", element(name, x, site)?)),
    }
}

/// The JSON text of a VARCHAR object key, raising DuckDB's `error` where the key is NULL; a NULL constant key refuses.
pub(crate) fn key_member(
    name: &str,
    key: &Emitted,
    error: &str,
    site: Site<'_>,
) -> Result<String, Refusal> {
    match &key.constant {
        Some(Constant::Null) => Err(refused_function(
            name,
            "DuckDB rejects a NULL object key".to_owned(),
        )),
        Some(Constant::Text(_)) => member(name, key, site),
        _ => Ok(format!(
            "IFNULL({}, ERROR({}))",
            element(name, key, site)?,
            string_literal(error)
        )),
    }
}

/// The JSON text DuckDB writes for a value, NULL where it is NULL.
fn element(name: &str, x: &Emitted, site: Site<'_>) -> Result<String, Refusal> {
    match x.data_type {
        DuckdbType::Signed { .. } | DuckdbType::Unsigned { .. } => {
            Ok(format!("CAST({} AS STRING)", x.sql))
        }
        DuckdbType::Boolean => Ok(format!("IF({}, 'true', 'false')", x.sql)),
        DuckdbType::Varchar => Ok(json_text(
            &format!("NULLIF(TO_JSON_STRING({}), 'null')", x.sql),
            false,
        )),
        DuckdbType::Double => {
            site.log.divergence(DOUBLE_TEXT_DIVERGENCE, name);
            Ok(json_double_sql(&x.sql))
        }
        DuckdbType::Json => Ok(json_read(name, (x, None), Read::Json, site)?.sql),
        other => Err(outside_function(
            name,
            format!(
                "no rule writes a {} as JSON text as DuckDB does",
                other.name()
            ),
        )),
    }
}

/// `text` as a JSON string, as DuckDB writes it: quotes and backslashes escaped, control characters as `\b`, `\f`, `\n`, `\r`, `\t` or `\u00XX`.
fn json_string(text: &str) -> String {
    let mut written = String::with_capacity(text.len() + 2);
    written.push('"');
    for character in text.chars() {
        match character {
            '"' => written.push_str("\\\""),
            '\\' => written.push_str("\\\\"),
            '\u{8}' => written.push_str("\\b"),
            '\u{c}' => written.push_str("\\f"),
            '\n' => written.push_str("\\n"),
            '\r' => written.push_str("\\r"),
            '\t' => written.push_str("\\t"),
            control if u32::from(control) < JSON_CONTROL_LIMIT => {
                written.push_str(&format!("\\u{:04X}", u32::from(control)));
            }
            other => written.push(other),
        }
    }
    written.push('"');
    written
}

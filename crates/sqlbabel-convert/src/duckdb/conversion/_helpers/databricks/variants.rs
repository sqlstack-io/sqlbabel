//! Project known VARIANT shapes before the two engines' null and type tags diverge.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    column, expression, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{list, outside, understood};
use crate::duckdb::conversion::constants::JSON_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn invalid() -> Refusal {
    outside(
        "cast",
        "VARIANT projection needs a known integer, integer list or single integer field".to_owned(),
    )
}

fn variant(node: &Value) -> Result<&Value, Refusal> {
    let cast = &node["cast"];
    if !cast["to"]["name"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("variant"))
    {
        return Err(invalid());
    }
    understood(cast, "cast", &["this", "to"])?;
    Ok(&cast["this"])
}

pub(super) fn variant_projection(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let int = DuckdbType::INTEGER;
    let size = DuckdbType::Unsigned { bits: 64 };
    let integer = |n: &Value| {
        if n.get("column").is_none() && n.get("literal").is_none() {
            return Err(invalid());
        }
        let (sql, ty) = expression(n, input, log)?;
        if ty != int {
            return Err(invalid());
        }
        Ok(sql)
    };
    let as_int = matches!(node["cast"]["to"]["data_type"].as_str(), Some("int"));
    let value = if as_int { &node["cast"]["this"] } else { node };
    if as_int && let Ok(inner) = variant(value) {
        let _rule = log.rule(JSON_RULE);
        understood(&node["cast"], "cast", &["this", "to"])?;
        return Ok(Some((integer(inner)?, int)));
    }
    let call = &value["function"];
    if !call["name"]
        .as_str()
        .is_some_and(|s| s.to_ascii_lowercase().starts_with("variant_"))
    {
        return Ok(None);
    }
    let _rule = log.rule(JSON_RULE);
    if as_int {
        understood(&node["cast"], "cast", &["this", "to"])?;
    }
    let (name, [base, args @ ..]) = scalar(call)? else {
        return Err(invalid());
    };
    if matches!(name.as_str(), "variant_comparator") {
        return Err(outside(
            "variant_comparator",
            "Databricks cannot reproduce DuckDB's internal VARIANT sort-key bytes".to_owned(),
        ));
    }
    if let Some(group) = base.get("function") {
        let (op, members) = scalar(group)?;
        return Ok(Some(match (name.as_str(), op.as_str(), members, args) {
            ("variant_array_length", "variant_group_array", [item], []) if !as_int => {
                integer(item)?;
                ("NULLIF(COUNT(*), 0)".to_owned(), size)
            }
            ("variant_extract_string", "variant_group_object", [key, item], [wanted])
                if !as_int =>
            {
                let cast = &key["cast"];
                understood(cast, "cast", &["this", "to"])?;
                let (key, ty) = column(&cast["this"]["column"], &input.columns)?;
                if !matches!(cast["to"]["data_type"].as_str(), Some("var_char"))
                    || !ty.is_integer()
                    || !input.distinct.contains(&key)
                {
                    return Err(invalid());
                }
                let item = integer(variant(item)?)?;
                let wanted = string_literal(literal(wanted)?);
                (
                    format!(
                        "MAX(IF(CAST(`{key}` AS STRING) = {wanted}, CAST({item} AS STRING), NULL))"
                    ),
                    DuckdbType::Varchar,
                )
            }
            _ => return Err(invalid()),
        }));
    }
    let inner = variant(base)?;
    let result = if let Some(object) = inner.get("struct") {
        let fields = understood(object, "struct", &["fields"])?;
        let [entry] = list(fields, "fields") else {
            return Err(invalid());
        };
        let key = entry[0].as_str().ok_or_else(invalid)?;
        let item = integer(&entry[1])?;
        match (as_int, name.as_str(), args) {
            (true, "variant_extract", [k]) if literal(k)? == key => (item, int),
            (false, "variant_extract_string", [k]) if literal(k)? == key => {
                (format!("CAST({item} AS STRING)"), DuckdbType::Varchar)
            }
            (false, "variant_exists", [k]) if literal(k)? == key => {
                ("TRUE".to_owned(), DuckdbType::Boolean)
            }
            (false, "variant_keys", []) => (
                format!("ARRAY({})", string_literal(key)),
                DuckdbType::list_of(DuckdbType::Varchar),
            ),
            (false, "variant_type", []) => ("'OBJECT'".to_owned(), DuckdbType::Varchar),
            _ => return Err(invalid()),
        }
    } else if let Some(array) = inner.get("array") {
        let fields = understood(array, "array", &["expressions"])?;
        let items = list(fields, "expressions")
            .iter()
            .map(integer)
            .collect::<Result<Vec<_>, _>>()?;
        if items.is_empty() || as_int {
            return Err(invalid());
        }
        match (name.as_str(), args) {
            ("variant_array_length", []) => (format!("CAST({} AS BIGINT)", items.len()), size),
            ("variant_contains", [needle]) if variant(needle)?.get("literal").is_some() => {
                let n = integer(variant(needle)?)?;
                (
                    format!(
                        "COALESCE(ARRAY_CONTAINS(ARRAY({}), {n}), FALSE)",
                        items.join(", ")
                    ),
                    DuckdbType::Boolean,
                )
            }
            _ => return Err(invalid()),
        }
    } else {
        let item = integer(inner)?;
        match (as_int, name.as_str(), args) {
            (true, "variant_normalize", []) => (item, int),
            (false, "variant_typeof", []) => (
                format!("IF({item} IS NULL, 'VARIANT_NULL', 'INT32')"),
                DuckdbType::Varchar,
            ),
            _ => return Err(invalid()),
        }
    };
    Ok(Some(result))
}

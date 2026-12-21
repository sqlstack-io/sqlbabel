//! Preserve the registered object type checks, including their source error sites.

use serde_json::Value;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::variants::main::json_is_kind::json_is_kind;
use sqlbabel_blocks::variants::main::json_kind_cast::json_kind_cast;
use sqlbabel_blocks::variants::main::json_object_delete::json_object_delete;
use sqlbabel_blocks::variants::main::json_object_keys::json_object_keys;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::string_literal;
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::variant_documents::invalid;
use crate::duckdb::conversion::models::DuckdbType;

fn delete_keys(expr: &Value) -> Result<Vec<String>, Refusal> {
    let row = &expr["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0];
    let keys = &row["function"]["args"][1]["named_argument"]["value"]["cast"]["this"];
    keys["array"]["expressions"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .map(|item| literal(item).map(str::to_owned))
        .collect()
}

fn object_result(
    values: &[String],
    x: &str,
    delete: Option<&[String]>,
    id: &str,
) -> Result<String, Refusal> {
    let mut sql = format!("CASE WHEN {x} IS NULL OR {x} = 'null' THEN NULL");
    for text in values {
        let value: Value = serde_json::from_str(text).map_err(|_| invalid())?;
        let Value::Object(mut items) = value else {
            continue;
        };
        let output = if let Some(keys) = delete {
            for key in keys {
                items.remove(key);
            }
            Value::Object(items)
        } else {
            Value::Array(items.keys().cloned().map(Value::String).collect())
        };
        sql.push_str(&format!(
            " WHEN {x} = {} THEN {}",
            string_literal(text),
            string_literal(&output.to_string())
        ));
    }
    Ok(format!(
        "{sql} ELSE CAST(RAISE_ERROR('sqlbabel:100071#{id}: Failed to cast variant value to OBJECT') AS STRING) END"
    ))
}

pub(super) fn object_projection(
    expr: &Value,
    source: &str,
    (x, values): (&str, &[String]),
    tag: Option<&str>,
) -> Result<(String, DuckdbType), Refusal> {
    let log = ProvenanceLog::default();
    let (inner, ty) = if tag.is_some() {
        (&expr["function"]["args"][1], DuckdbType::Varchar)
    } else {
        (expr, DuckdbType::Json)
    };
    let matches = |sql: &str| match tag {
        Some(site) => matches_formula(
            expr,
            &format!("sqlbabel.variant_json_text_v2('{site}', {sql})"),
        ),
        None => matches_formula(expr, sql),
    };
    for (kind, start) in [("ARRAY", '['), ("OBJECT", '{')] {
        let (cast, ids) = identify_raises(&json_kind_cast(source, kind, &log));
        let check = json_is_kind(source, kind, &log);
        let guarded = format!(
            "(CASE WHEN (({check} OR ({source} IS NULL)) OR (json_type({source}) = 'NULL')) THEN {cast} END)"
        );
        if matches(&guarded)? {
            return Ok((
                format!("CASE WHEN SUBSTRING({x}, 1, 1) = '{start}' THEN {x} END"),
                ty,
            ));
        }
        if matches(&cast)? {
            if let [id] = ids.as_slice() {
                return Ok((object_result(values, x, Some(&[]), id)?, ty));
            }
            return Ok((
                format!(
                    "CASE WHEN {x} IS NULL OR {x} = 'null' THEN NULL WHEN SUBSTRING({x}, 1, 1) = '[' THEN {x} ELSE CONCAT('[', {x}, ']') END"
                ),
                ty,
            ));
        }
    }
    let (keys, ids) = identify_raises(&json_object_keys(source, &log));
    if let [id] = ids.as_slice()
        && matches(&keys)?
    {
        return Ok((object_result(values, x, None, id)?, ty));
    }
    let delete = delete_keys(inner)?;
    let quoted: Vec<String> = delete
        .iter()
        .map(|s| format!("'{}'", s.replace('\'', "''")))
        .collect();
    let (sql, ids) = identify_raises(&json_object_delete(source, &quoted, &log));
    if let [id] = ids.as_slice()
        && matches(&sql)?
    {
        return Ok((object_result(values, x, Some(&delete), id)?, ty));
    }
    Err(invalid())
}

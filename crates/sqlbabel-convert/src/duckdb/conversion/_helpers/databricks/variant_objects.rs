//! Preserve the registered object type checks, including their source error sites.

use serde_json::Value;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::semi_structured::main::json_get_computed::json_get_computed;
use sqlbabel_blocks::variants::main::json_array_size::json_array_size;
use sqlbabel_blocks::variants::main::json_is_kind::json_is_kind;
use sqlbabel_blocks::variants::main::json_kind_cast::json_kind_cast;
use sqlbabel_blocks::variants::main::json_object_agg::json_object_agg;
use sqlbabel_blocks::variants::main::json_object_construct::json_object_construct;
use sqlbabel_blocks::variants::main::json_object_delete::json_object_delete;
use sqlbabel_blocks::variants::main::json_object_keys::json_object_keys;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::string_literal;
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::variant_documents::invalid;
use crate::duckdb::conversion::models::DuckdbType;

/// Compare keys literally, so empty keys, dots and wildcards never become paths.
pub(super) fn computed_get(
    expr: &Value,
    (source, x, values): (&str, &str, &[String]),
    (relation, (step, ty)): (&str, &(String, DuckdbType)),
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let index = match ty {
        DuckdbType::Varchar => false,
        DuckdbType::Decimal { scale: 0, .. } => true,
        _ => return Err(invalid()),
    };
    let col = format!(r#""{relation}"."{step}""#);
    if !matches_formula(expr, &json_get_computed(source, (&col, index), log))? {
        return Err(invalid());
    }
    let mut cases = String::new();
    for text in values {
        let value: Value = serde_json::from_str(text).map_err(|_| invalid())?;
        let mut items = String::new();
        match value {
            Value::Array(array) if index => {
                for (i, element) in array.iter().enumerate() {
                    items.push_str(&format!(
                        " WHEN {i} THEN {}",
                        string_literal(&element.to_string())
                    ));
                }
            }
            Value::Object(object) if !index => {
                for (key, element) in object {
                    items.push_str(&format!(
                        " WHEN {} THEN {}",
                        string_literal(&key),
                        string_literal(&element.to_string())
                    ));
                }
            }
            _ => continue,
        }
        if !items.is_empty() {
            cases.push_str(&format!(
                " WHEN {} THEN CASE `{relation}`.`{step}`{items} END",
                string_literal(text)
            ));
        }
    }
    if cases.is_empty() {
        return Ok("CAST(NULL AS STRING)".to_owned());
    }
    Ok(format!("CASE {x}{cases} END"))
}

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

/// The reader's OBJECT_AGG of `key` and `value` over the window `over`, as the writer matches it.
pub(super) fn object_agg_formula((key, value): (&str, &str), over: &str) -> String {
    json_object_agg((key, value), (false, over), &ProvenanceLog::default())
}

/// The reader's ARRAY_SIZE of OBJECT_KEYS of `object`, with its raise identified as the writer matches it.
pub(super) fn key_count_formula(object: &str) -> String {
    let log = ProvenanceLog::default();
    json_array_size(&identify_raises(&json_object_keys(object, &log)).0, &log)
}

/// The reader's object of constant keys and JSON values, NULL values kept as JSON null, as the writer matches it.
pub(super) fn kept_object_formula(pairs: &[(String, String)]) -> String {
    json_object_construct(pairs, (true, true), &ProvenanceLog::default())
}

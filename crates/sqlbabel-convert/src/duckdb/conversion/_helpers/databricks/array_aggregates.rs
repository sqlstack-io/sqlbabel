//! Distinct values and maximum per-array multiplicities over closed rows.

use serde_json::Value;
use sqlbabel_blocks::aggregates::main::multiset_union::multiset_union;
use sqlbabel_blocks::arrays::main::json_array_sort::json_array_sort;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::bound_column;
use crate::duckdb::conversion::_helpers::databricks::json_containers::checked;
use crate::duckdb::conversion::_helpers::databricks::json_types::{site, supported};
use crate::duckdb::conversion::_helpers::databricks::moments::{
    matches_formula, partition, qualified,
};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::variant_documents::invalid;
use crate::duckdb::conversion::constants::QUOTIENT_SITE_DIGITS;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

/// The reader's ARRAY_SORT of a JSON array, which checked maps also sort their keys with.
pub(super) fn sorted_json_array(sql: &str, log: &ProvenanceLog) -> String {
    json_array_sort(sql, log)
}

/// Recover parameters only. The rebuilt expression must match in full below.
fn parameter<'a>(node: &'a Value, kind: &str) -> Option<&'a Value> {
    match node {
        Value::Array(items) => items.iter().find_map(|x| parameter(x, kind)),
        Value::Object(fields) => fields
            .get(kind)
            .filter(|v| !matches!(kind, "column") || !v["table"].is_null())
            .or_else(|| {
                fields
                    .iter()
                    .filter(|(k, _)| !matches!(k.as_str(), "over"))
                    .find_map(|(_, v)| parameter(v, kind))
            }),
        _ => None,
    }
}

fn plain(text: &str) -> bool {
    text.is_ascii() && !text.chars().any(char::is_control)
}

fn element_type(values: &[String]) -> Result<&'static str, Refusal> {
    let mut kind = None;
    for text in values {
        if !supported(text, false) {
            return Err(invalid());
        }
        let items = serde_json::from_str::<Vec<Value>>(text).map_err(|_| invalid())?;
        for item in items {
            let ty = match item {
                Value::Null => continue,
                Value::String(s) if plain(&s) => "STRING",
                Value::Number(n) if n.as_i64().is_some_and(|x| x.unsigned_abs() < 1 << 53) => {
                    "BIGINT"
                }
                _ => return Err(invalid()),
            };
            if kind.replace(ty).is_some_and(|old| old != ty) {
                return Err(invalid());
            }
        }
    }
    Ok(kind.unwrap_or("STRING"))
}

fn union(key: &str, values: &[String], window: &str) -> Result<String, Refusal> {
    let ty = element_type(values)?;
    let bag = format!("FILTER(FROM_JSON(`{key}`, 'ARRAY<{ty}>'), v -> v IS NOT NULL)");
    let copies = "ARRAY_MAX(TRANSFORM(bags, b -> SIZE(FILTER(b, y -> y = x))))";
    Ok(format!(
        "TRANSFORM(ARRAY(COLLECT_LIST({bag}){window}), bags -> FLATTEN(TRANSFORM(ARRAY_DISTINCT(FLATTEN(bags)), x -> ARRAY_REPEAT(x, {copies}))))[0]"
    ))
}

pub(super) fn array_aggregate(
    expr: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, bool), Refusal> {
    let inner = &expr["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0];
    let col = parameter(inner, "column").ok_or_else(invalid)?;
    let (key, ty) = bound_column(col, input)?;
    let source = qualified(col)?;
    let (over, window) = partition(parameter(inner, "window_function"), input)?;
    let values = input
        .text_values
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v);
    let (sql, target) = if let Some(tag) = site(inner) {
        if ty != DuckdbType::Varchar {
            return Err(invalid());
        }
        let json = checked(tag, &source);
        let array = format!(
            "list_transform([{json}], lambda j: (CASE WHEN j IS NULL OR json_type(j) = 'NULL' THEN NULL WHEN json_type(j) <> 'ARRAY' THEN CAST(json_array(j) AS JSON) ELSE j END))[1]"
        );
        (
            multiset_union(&array, &over),
            union(&key, values.ok_or_else(invalid)?, &window)?,
        )
    } else {
        match ty {
            DuckdbType::Decimal { scale: 0, .. } if input.small_decimals.contains(&key) => (),
            DuckdbType::Varchar if values.is_some_and(|vs| vs.iter().all(|s| plain(s))) => (),
            _ => return Err(invalid()),
        }
        (
            format!(
                "to_json(coalesce(list(DISTINCT {source}) FILTER (WHERE {source} IS NOT NULL){over}, []))"
            ),
            format!("COLLECT_SET(`{key}`){window}"),
        )
    };
    let result = if inner.get("cast").is_some() {
        if !matches_formula(expr, &identify_raises(&json_array_sort(&sql, log)).0)? {
            return Err(invalid());
        }
        format!("TO_JSON(ARRAY_SORT({target}))")
    } else {
        let body = &expr["subscript"]["this"]["function"]["args"][1]["lambda"]["body"];
        let message =
            literal(&body["case"]["else_"]["cast"]["this"]["cast"]["this"]["cast"]["this"])?;
        let id = message
            .strip_prefix("array_agg_order#")
            .and_then(|s| s.strip_suffix(": ARRAY_AGG of several values in no defined order"))
            .ok_or_else(invalid)?;
        if id.len() != QUOTIENT_SITE_DIGITS || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        let error = raised(message);
        let guard = format!(
            "list_transform([{sql}], lambda ordered_array: CASE WHEN ordered_array IS NULL OR len(list_distinct(CAST(ordered_array AS JSON[]))) <= 1 THEN ordered_array ELSE CAST({error} AS JSON) END)[1]"
        );
        if !matches_formula(expr, &guard)? {
            return Err(invalid());
        }
        format!(
            "TRANSFORM(ARRAY({target}), xs -> CASE WHEN SIZE(ARRAY_DISTINCT(xs)) <= 1 THEN TO_JSON(xs) ELSE RAISE_ERROR('{message}') END)[0]"
        )
    };
    Ok((result, !window.is_empty()))
}

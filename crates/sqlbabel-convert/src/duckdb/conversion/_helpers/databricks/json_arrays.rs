//! Keep mixed JSON element types when translating closed array projections.

use serde_json::Value;
use sqlbabel_blocks::arrays::main::json_array_flatten::json_array_flatten;
use sqlbabel_blocks::arrays::main::json_array_remove_at::json_array_remove_at;
use sqlbabel_blocks::arrays::main::json_array_reverse::json_array_reverse;
use sqlbabel_blocks::arrays::main::json_array_slice::json_array_slice;
use sqlbabel_blocks::arrays::main::json_to_array::json_to_array;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::variants::main::json_array_compact::json_array_compact;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::string_literal;
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::support::tree::outside;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

fn invalid() -> Refusal {
    outside(
        "json",
        "expected a validated array with the original element and null guards".to_owned(),
    )
}

/// Encode individual elements as strings so JSON null survives array operations.
fn elements(value: &Value) -> Result<String, Refusal> {
    let array = value.as_array().ok_or_else(invalid)?;
    let items = array
        .iter()
        .map(|v| string_literal(&v.to_string()))
        .collect::<Vec<_>>();
    Ok(format!(
        "CAST(ARRAY({}) AS ARRAY<STRING>)",
        items.join(", ")
    ))
}

fn render(array: &str) -> String {
    format!("CONCAT('[', ARRAY_JOIN({array}, ','), ']')")
}

/// A negative offset counts from the end. Filtering zero-based indices clamps slice bounds naturally.
fn indexed(expr: &Value, checked: &str, input: &DatabricksInput) -> Result<String, Refusal> {
    let (relation, _) = input.relation.as_ref().ok_or_else(invalid)?;
    let log = ProvenanceLog::default();
    let source = |key: &str| format!("CAST(\"{relation}\".\"{key}\" AS BIGINT)");
    let target = |key: &str| format!("`{relation}`.`{key}`");
    let offset =
        |key: &str| format!("CASE WHEN {key} < 0 THEN SIZE(@items@) + {key} ELSE {key} END");
    let (condition, guard) = match input.int_decimals.as_slice() {
        [key] => {
            let expected = identify_raises(&json_array_remove_at(checked, &source(key), &log)).0;
            if !matches_formula(expr, &expected)? {
                return Err(invalid());
            }
            let p = target(key);
            (format!("i <> {}", offset(&p)), format!("{p} IS NOT NULL"))
        }
        [first, last] => {
            let expected = identify_raises(&json_array_slice(
                (checked, &source(first), &source(last)),
                &log,
            ))
            .0;
            if !matches_formula(expr, &expected)? {
                return Err(invalid());
            }
            let (a, b) = (target(first), target(last));
            (
                format!("i >= {} AND i < {}", offset(&a), offset(&b)),
                format!("{a} IS NOT NULL AND {b} IS NOT NULL"),
            )
        }
        _ => return Err(invalid()),
    };
    Ok(format!(
        "CASE WHEN {guard} THEN {} END",
        render(&format!("FILTER(@items@, (e, i) -> {condition})"))
    ))
}

pub(super) fn array_projection(
    expr: &Value,
    checked: &str,
    (x, values): (&str, &[String]),
    input: &DatabricksInput,
) -> Result<(String, DuckdbType), Refusal> {
    let log = ProvenanceLog::default();
    let keep = matches_formula(expr, &json_to_array(checked, &log))?;
    let reverse = matches_formula(expr, &json_array_reverse(checked, &log))?;
    let compact = matches_formula(expr, &identify_raises(&json_array_compact(checked, &log)).0)?;
    let (flatten, ids) = identify_raises(&json_array_flatten(checked, &log));
    let filter = if !keep && !reverse && !compact && !matches_formula(expr, &flatten)? {
        Some(indexed(expr, checked, input)?)
    } else {
        None
    };
    let mut cases: Vec<String> = Vec::new();
    for text in values {
        let value = serde_json::from_str::<Value>(text).map_err(|_| invalid())?;
        if !serde_json::to_string(&value).is_ok_and(|encoded| encoded == *text)
            || text.contains(['\\', '\u{7f}'])
        {
            return Err(invalid());
        }
        let sql = if let Some(filter) = &filter {
            filter.replace("@items@", &elements(&value)?)
        } else if (keep || reverse) && !value.is_array() {
            if value.is_null() {
                continue;
            }
            format!("CONCAT('[', {x}, ']')")
        } else if keep {
            x.to_owned()
        } else if reverse {
            render(&format!("REVERSE({})", elements(&value)?))
        } else if compact {
            render(&format!("FILTER({}, e -> e <> 'null')", elements(&value)?))
        } else {
            let items = value.as_array().ok_or_else(invalid)?;
            if items.is_empty() {
                x.to_owned()
            } else if items.iter().all(Value::is_array) {
                let arrays = items.iter().map(elements).collect::<Result<Vec<_>, _>>()?;
                render(&format!("FLATTEN(ARRAY({}))", arrays.join(", ")))
            } else {
                let [_, id] = ids.as_slice() else {
                    return Err(invalid());
                };
                format!(
                    "CAST(RAISE_ERROR('sqlbabel:100107#{id}: Not an array: element of the array is not an array') AS STRING)"
                )
            }
        };
        cases.push(format!("WHEN {} THEN {sql}", string_literal(text)));
    }
    let sql = if cases.is_empty() {
        "CAST(NULL AS STRING)".to_owned()
    } else {
        format!("CASE {x} {} ELSE CAST(NULL AS STRING) END", cases.join(" "))
    };
    Ok((sql, DuckdbType::Json))
}

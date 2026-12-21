//! Bind a CTE's outer column names before deriving input types and literal facts.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::fixtures::positional_rows;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, outside, understood};
use crate::duckdb::conversion::constants::MAX_TREE_DEPTH;
use crate::duckdb::conversion::models::DuckdbType;

fn typed_cell(cell: &Value, to: &Value) -> Result<Value, Refusal> {
    let kind = target_type(to)?;
    let value = if let Some(cast) = cell.get("cast") {
        let cast = understood(cast, "cast", &["this", "to"])?;
        if target_type(field(cast, "to"))? != kind {
            return Err(outside("values", "mixed VALUES types".to_owned()));
        }
        field(cast, "this")
    } else {
        cell
    };
    let valid = match kind {
        DuckdbType::Boolean => value.get("boolean").is_some(),
        DuckdbType::BIGINT if value.get("null").is_none() => {
            let literal = value.get("neg").map_or(value, |neg| &neg["this"]);
            let invalid = || outside("values", "expected a matching literal".to_owned());
            let text = literal["literal"]["value"].as_str().ok_or_else(invalid)?;
            text.parse::<i64>().map_err(|_| invalid())?;
            matches!(literal["literal"]["literal_type"].as_str(), Some("number"))
        }
        DuckdbType::BIGINT => true,
        _ => return Err(outside("values", "expected BIGINT or BOOLEAN".to_owned())),
    };
    if !valid && value.get("null").is_none() {
        return Err(outside("values", "expected a matching literal".to_owned()));
    }
    Ok(json!({"cast":{"this":value,"to":to}}))
}

pub(super) fn named_rows(node: &Value, names: &[Value]) -> Result<Option<Value>, Refusal> {
    if names.is_empty() {
        return positional_rows(node);
    }
    let invalid = || {
        outside(
            "cte",
            "expected one typed value column and optional ordinal".to_owned(),
        )
    };
    let values = understood(&node["values"], "values", &["expressions"])?;
    let rows = list(values, "expressions");
    if !matches!(names, [_] | [_, _]) || rows.is_empty() || rows.len() > MAX_TREE_DEPTH {
        return Err(invalid());
    }
    let first = &rows[0]["expressions"];
    let mut result = None;
    for (ordinal, row) in (1_i64..).zip(rows) {
        let cells = list(understood(row, "row", &["expressions"])?, "expressions");
        if cells.len() != names.len() {
            return Err(invalid());
        }
        let mut expressions: Vec<Value> = Vec::new();
        for (i, (cell, name)) in cells.iter().zip(names).enumerate() {
            let to = &first[i]["cast"]["to"];
            let value = typed_cell(cell, to)?;
            if i + 1 < names.len()
                && (target_type(to)? != DuckdbType::BIGINT
                    || integer(&value["cast"]["this"]) != Some(ordinal))
            {
                return Err(invalid());
            }
            expressions.push(json!({"alias":{"alias":name,"this":value}}));
        }
        let right = json!({"select":{"expressions":expressions}});
        result = Some(match result {
            None => right,
            Some(left) => json!({"union":{"left":left,"right":right,"all":true}}),
        });
    }
    Ok(result)
}

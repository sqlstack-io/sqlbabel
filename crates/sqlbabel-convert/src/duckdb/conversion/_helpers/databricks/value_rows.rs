//! Bind a CTE's outer column names before deriving input types and literal facts.

use crate::duckdb::conversion::_helpers::databricks::{
    aggregates::distinct_keys, expressions::name, query::project,
};
use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::casts::text_values;
use crate::duckdb::conversion::_helpers::databricks::fixtures::positional_rows;
use crate::duckdb::conversion::_helpers::databricks::lists::stable_column;
use crate::duckdb::conversion::_helpers::databricks::math::numeric_values;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::spatial_text::hex_columns;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::open_input::input_open;
use crate::duckdb::conversion::_helpers::support::tree::{field, flag, list, outside, understood};
use crate::duckdb::conversion::constants::{DOUBLE_DECIMAL_DIGITS, MAX_TREE_DEPTH};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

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
pub(super) fn renamed_fixture(
    sub: &Value,
    items: &[Value],
    log: &ProvenanceLog,
) -> Result<(String, Input), Refusal> {
    let invalid = || {
        outside(
            "with",
            "expected a positional projection of literal rows".to_owned(),
        )
    };
    let sub = understood(sub, "subquery", &["this", "alias", "column_aliases"])?;
    let alias = name(field(sub, "alias"))?;
    let tree = named_rows(field(sub, "this"), &[])?.ok_or_else(invalid)?;
    let (sql, mut source) = rows(&tree, log)?;
    let names = list(sub, "column_aliases");
    if names.len() != source.columns.len() || names.len() != items.len() {
        return Err(invalid());
    }
    for ((key, ty), (id, item)) in source.columns.iter().zip(names.iter().zip(items)) {
        let column = &item["alias"]["this"]["column"];
        if !matches!(ty, DuckdbType::Decimal { scale: 0, .. })
            || name(id)? != *key
            || name(&column["name"])? != *key
            || name(&column["table"])? != alias
        {
            return Err(invalid());
        }
    }
    source.relation = Some((alias.clone(), alias.clone()));
    let (projection, mut output) = project(items, Some(&source), log)?;
    output.distinct = distinct_keys(&tree, &output);
    Ok((
        format!("SELECT {projection} FROM ({sql}) AS `{alias}`"),
        output,
    ))
}

pub(super) fn rows(node: &Value, log: &ProvenanceLog) -> Result<(String, Input), Refusal> {
    if let Some(union) = node.get("union") {
        let fields = understood(union, "union", &["left", "right", "all"])?;
        let (left, columns) = rows(field(fields, "left"), log)?;
        let (right, other) = rows(field(fields, "right"), log)?;
        if !flag(fields, "all") || columns != other {
            return Err(outside(
                "union",
                "expected UNION ALL with equal column types and names".to_owned(),
            ));
        }
        return Ok((format!("{left} UNION ALL {right}"), columns));
    }
    let select = understood(&node["select"], "select", &["expressions"])?;
    let (items, columns) = project(list(select, "expressions"), None, log)?;
    Ok((format!("SELECT {items}"), columns))
}

/// `facts` with what the inline rows `input` show about its columns: distinct keys, hex, text and numeric value lists, decimal ranges and small lists. Unchanged under open input, when the writer may read nothing of the rows.
pub(super) fn value_facts(input: &Value, mut facts: Input) -> Result<Input, Refusal> {
    if input_open() {
        return Ok(facts);
    }
    facts.distinct = distinct_keys(input, &facts);
    facts.hex_values = hex_columns(input, &facts.columns)?;
    for (index, (name, ty)) in facts.columns.iter().enumerate() {
        if matches!(
            ty,
            DuckdbType::Varchar
                | DuckdbType::Json
                | DuckdbType::Uuid
                | DuckdbType::Interval
                | DuckdbType::Time
                | DuckdbType::Date
                | DuckdbType::Timestamp
                | DuckdbType::TimestampTz
        ) && let Some(values) = text_values(input, index)
        {
            facts.text_values.push((name.clone(), values));
        }
        if matches!(ty, DuckdbType::Double | DuckdbType::Signed { .. })
            && let Some(values) = numeric_values(input, index)
        {
            facts.numeric_values.push((name.clone(), values));
        }
        if let DuckdbType::Decimal { precision, scale } = *ty
            && let Some(values) = numeric_values(input, index)
        {
            if precision > DOUBLE_DECIMAL_DIGITS
                && scale <= DOUBLE_DECIMAL_DIGITS
                && values
                    .iter()
                    .flatten()
                    .all(|x| x.abs() < 10_f64.powi(i32::from(DOUBLE_DECIMAL_DIGITS - scale)))
            {
                facts.small_decimals.push(name.clone());
                if scale == 0
                    && values
                        .iter()
                        .flatten()
                        .all(|x| (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(x))
                {
                    facts.int_decimals.push(name.clone());
                }
            }
            facts.cast_values.push((name.clone(), values));
        }
        if matches!(ty, DuckdbType::List(_)) && stable_column(input, index) {
            facts.stable_grades.push(name.clone());
        }
    }
    Ok(facts)
}

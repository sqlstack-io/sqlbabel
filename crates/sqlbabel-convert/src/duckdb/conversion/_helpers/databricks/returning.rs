//! Returning writes on a private table without defaults, triggers or generated columns.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, local_table, mutation, unsupported, value,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::{column, expression, name};
use crate::duckdb::conversion::_helpers::support::tree::{list, understood};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

/// Only an unfiltered UPDATE returns the entire final table.
pub(crate) fn returning(
    mut node: Value,
    table: &str,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let (write, read) = if let Some(update) = node.get_mut("update") {
        let fields = understood(update, "update", &["table", "set", "returning"])?;
        let items = list(fields, "returning");
        if items.is_empty() {
            return Err(unsupported("expected UPDATE RETURNING"));
        }
        let mut columns: Vec<String> = Vec::new();
        for item in items {
            let (key, _) = column(&item["column"], &input.columns)?;
            columns.push(format!("`{key}`"));
        }
        update["returning"] = Value::Null;
        (
            mutation(&node, table, input, log)?,
            format!("SELECT {} FROM `{table}`", columns.join(", ")),
        )
    } else {
        inserted(&node["select"], table, input, log)?
    };
    checked(format!("BEGIN ATOMIC {write}; {read}; END"))
}

/// Reuse a typed literal, never a second evaluation of an expression or a scan of pre-existing rows.
fn inserted(
    select: &Value,
    table: &str,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, String), Refusal> {
    let fields = understood(select, "select", &["with", "expressions", "from"])?;
    let with = understood(&select["with"], "with", &["ctes"])?;
    let from = understood(&select["from"], "from", &["expressions"])?;
    let ([cte], [source], [item], [(key, ty @ DuckdbType::Signed { .. })]) = (
        list(with, "ctes"),
        list(from, "expressions"),
        list(fields, "expressions"),
        input.columns.as_slice(),
    ) else {
        return Err(unsupported(
            "expected one modifying CTE projecting one integer",
        ));
    };
    understood(cte, "cte", &["alias", "this"])?;
    let alias = name(&cte["alias"])?;
    if !local_table(&source["table"])?.eq_ignore_ascii_case(&alias)
        || alias.eq_ignore_ascii_case(table)
    {
        return Err(unsupported(
            "the projection must read only the modifying CTE",
        ));
    }
    let mut write = cte["this"]["insert"].clone();
    let insert_fields = understood(&write, "insert", &["table", "query", "returning"])?;
    let values = understood(&write["query"]["values"], "values", &["expressions"])?;
    let ([star], [row]) = (
        list(insert_fields, "returning"),
        list(values, "expressions"),
    ) else {
        return Err(unsupported("expected one VALUES row and RETURNING *"));
    };
    understood(&star["star"], "star", &[])?;
    let row = understood(row, "row", &["expressions"])?;
    let [literal] = list(row, "expressions") else {
        return Err(unsupported("expected a single integer literal"));
    };
    if !matches!(literal["literal"]["literal_type"].as_str(), Some("number")) {
        return Err(unsupported("the inserted value must be an integer literal"));
    }
    let sql = value(literal, *ty, &Input::default(), log)?;
    let projected = projection(item, input, log)?;
    write["returning"] = Value::Null;
    Ok((
        insert(&write, table, input, log)?,
        format!("SELECT {projected} FROM VALUES ({sql}) AS `{alias}`(`{key}`)"),
    ))
}

// DuckDB uses the source expression as the heading. The target's explicit cast changes it.
fn projection(item: &Value, input: &Input, log: &ProvenanceLog) -> Result<String, Refusal> {
    let (sql, _) = expression(item, input, log)?;
    if let Some(column) = item.get("column") {
        let label = name(&column["name"])?;
        return Ok(format!("{sql} AS `{label}`"));
    }
    let add = &item["add"];
    let label = name(&add["left"]["column"]["name"])?;
    let Some(n) = add["right"]["literal"]["value"]
        .as_str()
        .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
    else {
        return Err(unsupported("expected a column plus an integer literal"));
    };
    Ok(format!("{sql} AS `({label} + {n})`"))
}

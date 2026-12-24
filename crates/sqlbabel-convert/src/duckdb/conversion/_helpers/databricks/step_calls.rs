//! How Databricks lowers each named step it proves, over the reader's VARIANT values held as JSON text; `{name}` stands for the operand of that name.

use std::collections::BTreeMap;

use serde_json::Value;
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, string_literal};
use crate::duckdb::conversion::_helpers::support::tree::refused_function;
use crate::duckdb::conversion::models::DatabricksInput as Input;
use crate::duckdb::conversion::models::{DuckdbType, StepInputs};

/// Databricks's lowering of step `id`, or `None` when it has none.
pub(crate) fn databricks_step(id: &str) -> Option<&'static str> {
    match id {
        "snowflake.array_size" => Some("CAST(JSON_ARRAY_LENGTH({array}) AS DECIMAL(9,0))"),
        _ => None,
    }
}

/// The DuckDB type of Databricks's result for step `id`.
fn result_type(id: &str) -> Option<DuckdbType> {
    match id {
        "snowflake.array_size" => Some(DuckdbType::Decimal {
            precision: 9,
            scale: 0,
        }),
        _ => None,
    }
}

/// The DuckDB type of an operand of `family`, as the writer holds it.
fn operand_type(family: &str) -> Option<DuckdbType> {
    match family {
        "variant" => Some(DuckdbType::Json),
        _ => None,
    }
}

/// A call of a step a reader's site table placed in the writer's input: `args` are the quoted step id and its operands. Refused unless the conversion allows step calls, so a call in a query never becomes one.
pub(super) fn step_call(
    args: &[Value],
    columns: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let refusal = || refused_function("sqlbabel_step", "no placed step matches".to_owned());
    let [id, operands @ ..] = args else {
        return Err(refusal());
    };
    let id = id["literal"]["value"].as_str().ok_or_else(refusal)?;
    let step = all_steps()
        .iter()
        .find(|step| step.id == id)
        .filter(|step| step.operands.len() == operands.len())
        .ok_or_else(refusal)?;
    let (Some(lowering), Some(result)) = (databricks_step(id), result_type(id)) else {
        return Err(refusal());
    };
    let mut sql = lowering.to_owned();
    let mut families: Vec<String> = Vec::with_capacity(operands.len());
    for (operand, node) in step.operands.iter().zip(operands) {
        let family = operand.ty.family();
        let (value, ty) = expression(node, columns, log)?;
        if operand_type(&family) != Some(ty) {
            return Err(refused_function(
                "sqlbabel_step",
                "the step operand has another type".to_owned(),
            ));
        }
        sql = sql.replace(&format!("{{{}}}", operand.name), &format!("({value})"));
        families.push(family);
    }
    log.step_site(id, families);
    Ok((sql, result))
}

/// The Databricks column type holding an operand of `family`, or why Databricks cannot take one yet.
fn column_type(family: &str) -> Result<&'static str, String> {
    match family {
        "variant" => Ok("STRING"),
        other => Err(format!(
            "Databricks takes no step operand of family {other} yet"
        )),
    }
}

/// A Databricks query giving `lowering` over each input row as text, in row order; Databricks takes no settings.
pub(crate) fn databricks_step_script(
    (lowering, settings): (&str, &BTreeMap<String, String>),
    inputs: &StepInputs<'_>,
) -> Result<String, String> {
    if !settings.is_empty() {
        return Err("Databricks step lowerings take no settings".to_owned());
    }
    let StepInputs { operands, rows } = *inputs;
    let mut names: Vec<String> = vec!["ordinal".to_owned()];
    let mut typed: Vec<String> = vec!["ordinal".to_owned()];
    let mut bound = lowering.to_owned();
    for (k, (name, family)) in operands.iter().enumerate() {
        names.push(format!("c{k}"));
        typed.push(format!("CAST(c{k} AS {}) AS c{k}", column_type(family)?));
        bound = bound.replace(&format!("{{{name}}}"), &format!("c{k}"));
    }
    let mut values: Vec<String> = Vec::with_capacity(rows.len());
    for (ordinal, row) in rows.iter().enumerate() {
        let mut cells: Vec<String> = vec![ordinal.to_string()];
        cells.extend(
            row.iter()
                .map(|value| value.as_deref().map_or("NULL".to_owned(), string_literal)),
        );
        values.push(format!("({})", cells.join(", ")));
    }
    Ok(format!(
        "SELECT CAST({bound} AS STRING) FROM (SELECT {} FROM VALUES {} AS t({})) ORDER BY ordinal",
        typed.join(", "),
        values.join(", "),
        names.join(", ")
    ))
}

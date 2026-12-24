//! How ClickHouse lowers each named step it proves, over the reader's VARIANT values held as canonical JSON text; `{name}` stands for the operand of that name.

use std::collections::BTreeMap;

use serde_json::Value;
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, scalar, typed, unsupported,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, StepInputs};

/// ClickHouse's lowering of step `id`, or `None` when it has none.
pub(crate) fn clickhouse_step(id: &str) -> Option<&'static str> {
    match id {
        "snowflake.array_size" => {
            Some("if(JSONType({array}) = 'Array', toDecimal32(JSONLength({array}), 0), NULL)")
        }
        _ => None,
    }
}

/// The settings ClickHouse needs for its lowering of step `id`, each `name = value`: its JSON functions read integers past 64 bits only with the RapidJSON parser, as DuckDB does.
pub(crate) fn clickhouse_step_settings(id: &str) -> &'static [(&'static str, &'static str)] {
    match id {
        "snowflake.array_size" => &[("allow_simdjson", "0")],
        _ => &[],
    }
}

/// The DuckDB type of ClickHouse's result for step `id`.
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
pub(crate) fn step_call(
    args: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let [id, operands @ ..] = args else {
        return Err(unsupported("step call"));
    };
    let Some(Constant::Text(id)) = literal(id, log)?.constant else {
        return Err(unsupported("step call"));
    };
    let step = all_steps()
        .iter()
        .find(|step| step.id == id)
        .filter(|step| step.operands.len() == operands.len())
        .ok_or_else(|| unsupported("step call"))?;
    let (Some(lowering), Some(result)) = (clickhouse_step(&id), result_type(&id)) else {
        return Err(unsupported("step call"));
    };
    let mut sql = lowering.to_owned();
    let mut families: Vec<String> = Vec::with_capacity(operands.len());
    for (operand, node) in step.operands.iter().zip(operands) {
        let family = operand.ty.family();
        let (value, ty) = scalar(node, input, log)?;
        if operand_type(&family) != Some(ty) {
            return Err(unsupported("step operand"));
        }
        sql = sql.replace(&format!("{{{}}}", operand.name), &format!("({value})"));
        families.push(family);
    }
    log.step_site(&id, families);
    Ok((typed(&sql, result)?, result))
}

/// The ClickHouse column type holding an operand of `family`, or why ClickHouse cannot take one yet.
fn column_type(family: &str) -> Result<&'static str, String> {
    match family {
        "variant" => Ok("Nullable(String)"),
        other => Err(format!(
            "ClickHouse takes no step operand of family {other} yet"
        )),
    }
}

/// A ClickHouse string literal of `text`.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// A ClickHouse query giving `lowering` over each input row as text under `settings`, in row order, one JSON array a line.
pub(crate) fn clickhouse_step_script(
    (lowering, settings): (&str, &BTreeMap<String, String>),
    inputs: &StepInputs<'_>,
) -> Result<String, String> {
    let StepInputs { operands, rows } = *inputs;
    let mut columns: Vec<String> = vec!["ordinal UInt32".to_owned()];
    let mut bound = lowering.to_owned();
    for (k, (name, family)) in operands.iter().enumerate() {
        columns.push(format!("c{k} {}", column_type(family)?));
        bound = bound.replace(&format!("{{{name}}}"), &format!("c{k}"));
    }
    let mut values: Vec<String> = Vec::with_capacity(rows.len());
    for (ordinal, row) in rows.iter().enumerate() {
        let mut cells: Vec<String> = vec![ordinal.to_string()];
        cells.extend(
            row.iter()
                .map(|value| value.as_deref().map_or("NULL".to_owned(), quoted)),
        );
        values.push(format!("({})", cells.join(", ")));
    }
    let settings: Vec<String> = settings
        .iter()
        .map(|(name, value)| format!("{name} = {value}"))
        .collect();
    let settings = match settings.is_empty() {
        true => String::new(),
        false => format!(" SETTINGS {}", settings.join(", ")),
    };
    Ok(format!(
        "SELECT toString({bound}) FROM values({}, {}) ORDER BY ordinal{settings} FORMAT JSONCompactEachRow",
        quoted(&columns.join(", ")),
        values.join(", ")
    ))
}

//! How ClickHouse lowers each named step it proves, over the reader's VARIANT values held as canonical JSON text; `{name}` stands for the operand of that name.

use crate::duckdb::conversion::_helpers::support::templates::filled;
use std::collections::BTreeMap;

use serde_json::Value;
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::_helpers::support::step_operands::{number_result, step_operand};

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, scalar, typed, unsupported,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, StepInputs};

/// ClickHouse's lowering of step `id`, or `None` when it has none.
pub(crate) fn clickhouse_step(id: &str, types: &[SnowflakeType]) -> Option<String> {
    if let Some(lowering) = number_step(id, types) {
        return Some(lowering);
    }
    match id {
        "snowflake.array_size" => {
            Some("if(JSONType({array}) = 'Array', toDecimal32(JSONLength({array}), 0), NULL)")
        }
        "snowflake.array_contains" => Some(
            "multiIf({array} IS NULL OR {value} IS NULL, NULL, NOT startsWith({array}, '['), toBool(throwIf(1, {guard.0})), JSONType(assumeNotNull({value})) IN ('Object', 'Array', 'Double') OR arrayExists(i -> JSONType(assumeNotNull({array}), i) = 'Double' AND NOT (JSONExtractFloat(assumeNotNull({array}), i) != trunc(JSONExtractFloat(assumeNotNull({array}), i)) AND abs(JSONExtractFloat(assumeNotNull({array}), i)) >= 1e-6), range(1, JSONLength(assumeNotNull({array})) + 1)), toBool(throwIf(1, {guard.1})), has(arrayMap(i -> tuple(JSONType(assumeNotNull({array}), i), if(JSONType(assumeNotNull({array}), i) = 'String', JSONExtractString(assumeNotNull({array}), i), JSONExtractRaw(assumeNotNull({array}), i))), range(1, JSONLength(assumeNotNull({array})) + 1)), tuple(JSONType(assumeNotNull({value})), if(JSONType(assumeNotNull({value})) = 'String', JSONExtractString(assumeNotNull({value})), JSONExtractRaw(assumeNotNull({value}))))))",
        ),
        _ => None,
    }
    .map(str::to_owned)
}

/// The settings ClickHouse needs for its lowering of step `id`, each `name = value`: its JSON functions read integers past 64 bits only with the RapidJSON parser, as DuckDB does.
pub(crate) fn clickhouse_step_settings(id: &str) -> &'static [(&'static str, &'static str)] {
    match id {
        "snowflake.array_size" | "snowflake.array_contains" => &[("allow_simdjson", "0")],
        _ => &[],
    }
}

/// The DuckDB type of ClickHouse's result for step `id`.
fn result_type(id: &str, types: &[SnowflakeType]) -> Option<DuckdbType> {
    if let Some(ty) = number_result(id, types) {
        return Some(ty);
    }
    match id {
        "snowflake.array_size" => Some(DuckdbType::Decimal {
            precision: 9,
            scale: 0,
        }),
        "snowflake.array_contains" => Some(DuckdbType::Boolean),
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
        .filter(|step| step.operands.len() + step.guards.len() == operands.len())
        .ok_or_else(|| unsupported("step call"))?;
    let mut values: Vec<(String, String)> = Vec::with_capacity(operands.len());
    let mut families: Vec<String> = Vec::with_capacity(operands.len());
    let mut types: Vec<SnowflakeType> = Vec::new();
    for (operand, node) in step.operands.iter().zip(operands) {
        let family = operand.ty.family();
        let (value, ty) = scalar(node, input, log)?;
        let fixed = operand_type(&family);
        let Some((family, number)) = step_operand(family, ty, fixed) else {
            return Err(unsupported("step operand"));
        };
        values.push((operand.name.to_owned(), format!("({value})")));
        families.push(family);
        types.extend(number);
    }
    let (Some(lowering), Some(result)) = (clickhouse_step(&id, &types), result_type(&id, &types))
    else {
        return Err(unsupported("step call"));
    };
    for (k, node) in operands[step.operands.len()..].iter().enumerate() {
        let Some(Constant::Text(message)) = literal(node, log)?.constant else {
            return Err(unsupported("step call"));
        };
        values.push((format!("guard.{k}"), quoted(&message)));
    }
    log.step_site(&id, families);
    Ok((typed(&filled(&lowering, &values), result)?, result))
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
    let StepInputs {
        operands,
        rows,
        guards,
    } = *inputs;
    let mut columns: Vec<String> = vec!["ordinal UInt32".to_owned()];
    let mut bound = lowering.to_owned();
    for (k, (name, family)) in operands.iter().enumerate() {
        columns.push(format!("c{k} {}", column_type(family)?));
        bound = bound.replace(&format!("{{{name}}}"), &format!("c{k}"));
    }
    for (k, message) in guards.iter().enumerate() {
        bound = bound.replace(&format!("{{guard.{k}}}"), &quoted(message));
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

/// This writer's lowering of NUMBER step `id` over operands of `types`; it lowers none yet, so each is refused by name in its step proofs.
fn number_step(_: &str, _: &[SnowflakeType]) -> Option<String> {
    None
}

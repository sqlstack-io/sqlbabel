//! The aggregate steps over FLOAT pairs: covariances from sums that every order of addition gives alike.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::floats::constants::EXACT_FLOAT_SUM;
use crate::floats::main::exact_float_sum::exact_float_sum;
use crate::steps::models::{Discharge, Guard, Operand, OperandType, Property, Step, StepTypes};

const PAIR: &[Operand] = &[
    Operand {
        name: "y",
        ty: OperandType::Scalar("float"),
    },
    Operand {
        name: "x",
        ty: OperandType::Scalar("float"),
    },
    Operand {
        name: "over",
        ty: OperandType::Window,
    },
];

const ORDER: &[Guard] = &[Guard {
    name: "sum depending on the order of addition",
    raises: "float_sum_order#?: a FLOAT sum whose value depends on the order of addition",
    discharge: Discharge::Never,
}];

/// `COVAR_POP(y, x)` over FLOAT pairs.
pub(crate) const COVAR_POP: Step = Step {
    id: "snowflake.covar_pop",
    meaning: "COVAR_POP(y, x) over the FLOAT pairs where both are non-NULL: (Σxy − Σx·Σy / n) / n, NULL for no pair; a sum whose value depends on the order of addition raises",
    operands: PAIR,
    block: EXACT_FLOAT_SUM,
    types: StepTypes::Fixed,
    lowering: covariance_pop,
    result: float_type,
    guards: ORDER,
    properties: &[Property::Deterministic],
};

/// `COVAR_SAMP(y, x)` over FLOAT pairs.
pub(crate) const COVAR_SAMP: Step = Step {
    id: "snowflake.covar_samp",
    meaning: "COVAR_SAMP(y, x) over the FLOAT pairs where both are non-NULL: (Σxy − Σx·Σy / n) / (n − 1), NULL for fewer than two pairs; a sum whose value depends on the order of addition raises",
    operands: PAIR,
    block: EXACT_FLOAT_SUM,
    types: StepTypes::Fixed,
    lowering: covariance_samp,
    result: float_type,
    guards: ORDER,
    properties: &[Property::Deterministic],
};

fn float_type(_: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    Ok(SnowflakeType::Float)
}

fn covariance_pop(
    operands: &[String],
    _: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    covariance(operands, true, log)
}

fn covariance_samp(
    operands: &[String],
    _: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    covariance(operands, false, log)
}

/// (Σxy − Σx·Σy / n) / d over complete pairs, each sum exact in every order of addition, `over` after each aggregate.
fn covariance(
    operands: &[String],
    population: bool,
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [y, x, over] = operands else {
        return Err("a covariance takes y, x and its window".to_owned());
    };
    let complete = format!("{y} IS NOT NULL AND {x} IS NOT NULL");
    let kept = |sql: &str| format!("CASE WHEN {complete} THEN {sql} END");
    let count = format!("count({}){over}", kept("1"));
    let values = format!("CAST({count} AS DOUBLE)");
    let sum = |sql: &str| exact_float_sum(&kept(sql), "", over, log);
    let (fewest, divisor) = match population {
        true => (1, values.clone()),
        false => (2, format!("({values} - 1)")),
    };
    Ok(format!(
        "(CASE WHEN {count} < {fewest} THEN NULL ELSE ({} - {} * {} / {values}) / {divisor} END)",
        sum(&format!("({y}) * ({x})")),
        sum(x),
        sum(y),
    ))
}

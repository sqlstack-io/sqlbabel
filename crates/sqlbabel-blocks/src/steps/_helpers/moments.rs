//! The aggregate step over FLOAT values: a sum that every order of addition gives alike.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::floats::constants::EXACT_FLOAT_SUM;
use crate::floats::main::exact_float_sum::exact_float_sum;
use crate::steps::models::{Discharge, Guard, Operand, OperandType, Property, Step, StepTypes};

/// `SUM(value)` over FLOAT values, exact in every order of addition.
pub(crate) const FLOAT_SUM: Step = Step {
    id: crate::steps::constants::FLOAT_SUM_ID,
    meaning: "SUM(value) over FLOAT values: NULL for no non-NULL value, NaN when one is NaN, else the sum when every order of addition gives the same double; a sum whose value depends on the order of addition raises",
    operands: &[
        Operand {
            name: "value",
            ty: OperandType::Scalar("float"),
        },
        Operand {
            name: "over",
            ty: OperandType::Window,
        },
    ],
    block: EXACT_FLOAT_SUM,
    types: StepTypes::Fixed,
    lowering: float_sum,
    result: float_type,
    guards: &[Guard {
        name: "sum depending on the order of addition",
        raises: "float_sum_order#?: a FLOAT sum whose value depends on the order of addition",
        discharge: Discharge::Never,
    }],
    properties: &[Property::Deterministic],
};

fn float_type(_: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    Ok(SnowflakeType::Float)
}

/// The exact float sum of `value` with `over` after each aggregate.
fn float_sum(
    operands: &[String],
    _: &[SnowflakeType],
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [value, over] = operands else {
        return Err("a FLOAT sum takes its value and its window".to_owned());
    };
    Ok(exact_float_sum(value, "", over, log))
}

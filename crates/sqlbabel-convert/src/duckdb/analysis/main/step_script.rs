//! A writer's query running one lowering of a step over a proof's inputs.

use std::collections::BTreeMap;

use crate::duckdb::conversion::models::StepInputs;

/// `writer`'s query giving `lowering` over each input row as text under its `settings`, one JSON array a line in row order. Refuses a writer without a step runner or an operand family it cannot take.
pub fn step_script(
    writer: &str,
    lowering: (&str, &BTreeMap<String, String>),
    inputs: &StepInputs<'_>,
) -> Result<String, String> {
    crate::duckdb::conversion::main::_step_script::step_script(writer, lowering, inputs)
}

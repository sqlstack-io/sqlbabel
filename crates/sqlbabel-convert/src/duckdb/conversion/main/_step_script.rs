//! A writer's query running one lowering of a step over a proof's inputs.

use crate::duckdb::conversion::_helpers::queries::clickhouse_steps::clickhouse_step_script;
use crate::duckdb::conversion::models::StepInputs;

/// `writer`'s query giving `lowering` over each input row as text; refuses a writer without a step runner.
pub(in crate::duckdb) fn step_script(
    writer: &str,
    lowering: &str,
    inputs: &StepInputs<'_>,
) -> Result<String, String> {
    match writer {
        "clickhouse" => clickhouse_step_script(lowering, inputs),
        other => Err(format!("{other} has no step runner yet")),
    }
}

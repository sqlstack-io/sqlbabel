//! A writer's query running one lowering of a step over a proof's inputs.

use std::collections::BTreeMap;

#[cfg(feature = "databricks")]
use crate::duckdb::conversion::_helpers::databricks::step_calls::databricks_step_script;
use crate::duckdb::conversion::_helpers::expressions::step_calls::bigquery_step_script;
#[cfg(feature = "clickhouse")]
use crate::duckdb::conversion::_helpers::queries::clickhouse_steps::clickhouse_step_script;
use crate::duckdb::conversion::models::StepInputs;

/// `writer`'s query giving `lowering` over each input row as text under `settings`; refuses a writer without a step runner.
pub(in crate::duckdb) fn step_script(
    writer: &str,
    lowering: (&str, &BTreeMap<String, String>),
    inputs: &StepInputs<'_>,
) -> Result<String, String> {
    match writer {
        "bigquery" => bigquery_step_script(lowering, inputs),
        #[cfg(feature = "clickhouse")]
        "clickhouse" => clickhouse_step_script(lowering, inputs),
        #[cfg(feature = "databricks")]
        "databricks" => databricks_step_script(lowering, inputs),
        other => Err(format!("{other} has no step runner yet")),
    }
}

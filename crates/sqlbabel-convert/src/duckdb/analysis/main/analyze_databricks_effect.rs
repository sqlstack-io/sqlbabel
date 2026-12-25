//! Convert a closed DuckDB table fixture and its mutations to Databricks SQL.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::_helpers::one_statement::one_statement;
use crate::duckdb::conversion::main::_convert_databricks_effect::convert_databricks_effect;
use crate::duckdb::conversion::models::ConvertedEffect;

/// Parse every statement before converting any part of the case.
pub fn analyze_databricks_effect(
    (setup, statements): (&[String], &[String]),
    probes: &[String],
) -> Result<ConvertedEffect, Refusal> {
    let trees = setup
        .iter()
        .chain(statements)
        .map(|sql| one_statement(sql))
        .collect::<Result<Vec<_>, _>>()?;
    convert_databricks_effect(trees.split_at(setup.len()), probes)
}

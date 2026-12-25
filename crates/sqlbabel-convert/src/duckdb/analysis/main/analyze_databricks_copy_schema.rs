//! Check the complete schema inventory before translating a schema-only copy.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::_helpers::one_statement::one_statement;
use crate::duckdb::conversion::main::_convert_databricks_copy_schema::convert_databricks_copy_schema;
use crate::duckdb::conversion::models::ConvertedEffect;

/// The probes must observe the destination's columns and rows together.
pub fn analyze_databricks_copy_schema(
    (setup, statements): (&[String], &[String]),
    probe: &str,
) -> Result<ConvertedEffect, Refusal> {
    let trees = setup
        .iter()
        .chain(statements)
        .map(|sql| one_statement(sql))
        .collect::<Result<Vec<_>, _>>()?;
    convert_databricks_copy_schema(trees.split_at(setup.len()), probe)
}

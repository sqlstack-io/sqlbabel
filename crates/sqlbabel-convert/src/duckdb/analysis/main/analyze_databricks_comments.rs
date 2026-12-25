//! Convert a closed DuckDB column comment and its catalogue probe to Databricks SQL.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::_helpers::one_statement::one_statement;
use crate::duckdb::conversion::main::_convert_databricks_comments::convert_databricks_comments;
use crate::duckdb::conversion::models::ConvertedEffect;

/// Parse every statement before converting any part of the case.
pub fn analyze_databricks_comments(
    (setup, statements): (&[String], &[String]),
    probe: &str,
) -> Result<ConvertedEffect, Refusal> {
    let trees = setup
        .iter()
        .chain(statements)
        .map(|sql| one_statement(sql))
        .collect::<Result<Vec<_>, _>>()?;
    convert_databricks_comments(trees.split_at(setup.len()), probe)
}

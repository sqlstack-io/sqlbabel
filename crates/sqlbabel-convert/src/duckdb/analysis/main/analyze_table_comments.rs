//! Convert table rows and a comment catalogue to Databricks SQL.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::main::_one_statement::one_statement;
use crate::duckdb::conversion::main::_convert_table_comments::convert_table_comments;
use crate::duckdb::conversion::models::ConvertedEffect;

/// Bind a table snapshot and a separate catalogue of its table or view comments.
pub fn analyze_table_comments(
    (setup, statements): (&[String], &[String]),
    probes: (&str, &str),
) -> Result<ConvertedEffect, Refusal> {
    let trees = setup
        .iter()
        .chain(statements)
        .map(|sql| one_statement(sql))
        .collect::<Result<Vec<_>, _>>()?;
    convert_table_comments(trees.split_at(setup.len()), probes)
}

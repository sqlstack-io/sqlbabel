//! Parse a DuckDB case that comments on its own table, then convert it to ClickHouse with a comment probe.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::_helpers::one_statement::one_statement;
use crate::duckdb::conversion::main::_convert_clickhouse_comments::convert_clickhouse_comments;
use crate::duckdb::conversion::models::ConvertedEffect;

/// Parse every statement, then convert the case and read the comments of table `probe`.
pub fn analyze_clickhouse_comments(
    (setup, statements): (&[String], &[String]),
    probe: &str,
) -> Result<ConvertedEffect, Refusal> {
    let trees = setup
        .iter()
        .chain(statements)
        .map(|sql| one_statement(sql))
        .collect::<Result<Vec<_>, _>>()?;
    convert_clickhouse_comments(trees.split_at(setup.len()), probe)
}

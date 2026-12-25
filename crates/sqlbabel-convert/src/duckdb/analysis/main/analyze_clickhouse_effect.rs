//! Convert a DuckDB case that creates and changes its own tables to ClickHouse statements.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::_helpers::one_statement::one_statement;
use crate::duckdb::conversion::main::_convert_clickhouse_effect::convert_clickhouse_effect;
use crate::duckdb::conversion::models::ConvertedEffect;

/// Parse every statement before converting any part of the case.
pub fn analyze_clickhouse_effect(
    (setup, statements): (&[String], &[String]),
    probes: &[String],
) -> Result<ConvertedEffect, Refusal> {
    let trees = setup
        .iter()
        .chain(statements)
        .map(|sql| one_statement(sql))
        .collect::<Result<Vec<_>, _>>()?;
    convert_clickhouse_effect(trees.split_at(setup.len()), probes)
}

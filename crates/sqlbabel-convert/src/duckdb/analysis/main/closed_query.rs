//! Read a closed setup and the query that consumes it as one DuckDB query, for any writer.

use crate::duckdb::analysis::_helpers::one_statement::one_statement;
#[cfg(feature = "clickhouse")]
use crate::duckdb::analysis::main::analyze_clickhouse::analyze_clickhouse;
#[cfg(feature = "databricks")]
use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
#[cfg(any(feature = "databricks", feature = "clickhouse"))]
use crate::duckdb::analysis::models::{ClosedQuery, RelationRead};
use crate::duckdb::conversion::main::_convert_metric::convert_metric;
#[cfg(any(feature = "databricks", feature = "clickhouse"))]
use crate::duckdb::conversion::main::_snapshot_input::snapshot_input;
use crate::duckdb::conversion::models::{Converted, DuckdbOptions};
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::tokens::models::Dialect;

/// Convert a snapshot, catalogue or temporary metric input and the query reading it together.
pub fn closed_query(
    setup: &str,
    sql: &str,
    (target, options): (Dialect, DuckdbOptions),
) -> Option<Result<Converted, Refusal>> {
    #[cfg(any(feature = "databricks", feature = "clickhouse"))]
    if let Some(program) = RelationRead::write(setup, sql, target) {
        return Some(Ok(program));
    }
    #[cfg(any(feature = "databricks", feature = "clickhouse"))]
    let query = snapshot_input(|| ClosedQuery::bind(setup, sql).map(|bound| bound.sql));
    match target {
        #[cfg(feature = "databricks")]
        Dialect::Databricks => Some(analyze_databricks(&query?)),
        #[cfg(feature = "clickhouse")]
        Dialect::ClickHouse if query.is_some() => Some(analyze_clickhouse(&query?)),
        _ => {
            let (Ok(input), Ok(read)) = (one_statement(setup), one_statement(sql)) else {
                return None;
            };
            convert_metric(&input, &read, (target, options))
        }
    }
}

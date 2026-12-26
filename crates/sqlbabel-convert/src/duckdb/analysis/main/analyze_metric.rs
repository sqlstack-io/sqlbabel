//! Bind a metric to a temporary input before selecting the writer.

use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::tokens::models::Dialect;

use crate::duckdb::analysis::_helpers::metric_input::metric_query;
#[cfg(feature = "clickhouse")]
use crate::duckdb::conversion::main::_convert_clickhouse::convert_clickhouse;
#[cfg(feature = "databricks")]
use crate::duckdb::conversion::main::_convert_databricks::convert_databricks;
use crate::duckdb::conversion::main::_convert_statement::convert_statement;
use crate::duckdb::conversion::models::{Converted, DuckdbOptions};

/// Convert a single aggregate over a closed temporary table, if the input has that shape.
pub fn analyze_metric(
    setup: &str,
    sql: &str,
    target: Dialect,
) -> Option<Result<Converted, Refusal>> {
    let tree = metric_query(setup, sql)?;
    Some(match target {
        Dialect::BigQuery => convert_statement(&tree, DuckdbOptions::default(), None),
        #[cfg(feature = "clickhouse")]
        Dialect::ClickHouse => convert_clickhouse(&tree, false),
        #[cfg(feature = "databricks")]
        Dialect::Databricks => convert_databricks(&tree, None, (None, false)),
        _ => return None,
    })
}

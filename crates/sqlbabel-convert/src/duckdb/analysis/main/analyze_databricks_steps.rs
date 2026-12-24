//! Convert a self-contained DuckDB query whose step calls a reader's site table placed to Databricks SQL.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::main::_databricks_query::databricks_query;
use crate::duckdb::conversion::models::Converted;

/// [`analyze_databricks`](crate::duckdb::analysis::main::analyze_databricks::analyze_databricks), lowering each `sqlbabel_step` call the reader placed; for route tools that read a reader's own sites, never a query's text.
pub fn analyze_databricks_steps(sql: &str) -> Result<Converted, Refusal> {
    databricks_query(sql, (None, true))
}

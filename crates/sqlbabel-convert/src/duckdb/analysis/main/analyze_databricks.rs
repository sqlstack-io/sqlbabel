//! Convert a self-contained DuckDB query to Databricks SQL.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::main::_databricks_query::databricks_query;
use crate::duckdb::conversion::models::Converted;

/// Read one complete DuckDB query and check the emitted SQL with the Databricks parser.
pub fn analyze_databricks(sql: &str) -> Result<Converted, Refusal> {
    databricks_query(sql, (None, false))
}

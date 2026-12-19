//! Convert a self-contained DuckDB query to Databricks SQL.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::main::_analyze_with::analyze_with;
use crate::duckdb::conversion::main::_convert_databricks::convert_databricks;
use crate::duckdb::conversion::models::Converted;

/// Read one complete DuckDB query and check the emitted SQL with the Databricks parser.
pub fn analyze_databricks(sql: &str) -> Result<Converted, Refusal> {
    analyze_with(sql, |statement| convert_databricks(statement, None))
}

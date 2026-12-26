//! Convert a self-contained DuckDB query to Snowflake SQL.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::_helpers::analyze_with::analyze_with;
use crate::duckdb::conversion::main::_convert_snowflake::convert_snowflake;
use crate::duckdb::conversion::models::Converted;

/// Read one complete DuckDB query and check the emitted SQL with the Snowflake parser.
pub fn analyze_snowflake(sql: &str) -> Result<Converted, Refusal> {
    analyze_with(sql, |statement| convert_snowflake(statement, None))
}

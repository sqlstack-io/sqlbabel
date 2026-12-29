//! Convert one closed DuckDB query and check that ClickHouse reads it whole.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::_helpers::analyze_with::analyze_with;
use crate::duckdb::conversion::main::_convert_clickhouse::convert_clickhouse;
use crate::duckdb::conversion::models::Converted;

/// Convert a self-contained query for the UTC ClickHouse writer profile.
pub fn analyze_clickhouse(sql: &str) -> Result<Converted, Refusal> {
    analyze_with(sql, |tree| convert_clickhouse(tree, None, false))
}

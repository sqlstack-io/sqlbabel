//! Bind a temporary input to its consuming query without creating target objects.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::_helpers::catalogue::catalogue_query;
use crate::duckdb::analysis::_helpers::in_memory::snapshot_query;
use crate::duckdb::analysis::_helpers::one_statement::one_statement;
use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::main::_convert_databricks_setup::convert_databricks_setup;
use crate::duckdb::conversion::models::Converted;

/// Bind a closed in-memory snapshot or a temporary metric input to a read-only query.
pub fn analyze_databricks_setup(setup: &str, sql: &str) -> Result<Converted, Refusal> {
    if setup.starts_with("ATTACH ")
        && let Some(query) = snapshot_query(setup, sql)
    {
        return analyze_databricks(&query);
    }
    if let Some(query) = catalogue_query(setup, sql) {
        return analyze_databricks(&query);
    }
    convert_databricks_setup(&one_statement(setup)?, &one_statement(sql)?)
}

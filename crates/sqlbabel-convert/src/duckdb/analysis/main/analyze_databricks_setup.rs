//! Bind a temporary input to its consuming query without creating target objects.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::main::_one_statement::one_statement;
use crate::duckdb::conversion::main::_convert_databricks_setup::convert_databricks_setup;
use crate::duckdb::conversion::models::Converted;

/// Only a closed, read-only aggregate can consume the temporary relation.
pub fn analyze_databricks_setup(setup: &str, sql: &str) -> Result<Converted, Refusal> {
    convert_databricks_setup(&one_statement(setup)?, &one_statement(sql)?)
}

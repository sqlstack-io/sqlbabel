//! Bind a temporary input to its consuming query without creating target objects.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::_helpers::one_statement::one_statement;
use crate::duckdb::analysis::main::closed_query::closed_query;
use crate::duckdb::conversion::main::_convert_databricks_setup::convert_databricks_setup;
use crate::duckdb::conversion::models::Converted;
use sqlbabel_syntax::tokens::models::Dialect;

/// Bind a closed in-memory snapshot or a temporary metric input to a read-only query.
pub fn analyze_databricks_setup(setup: &str, sql: &str) -> Result<Converted, Refusal> {
    if let Some(query) = closed_query(setup, sql, (Dialect::Databricks, Default::default())) {
        return query;
    }
    convert_databricks_setup(&one_statement(setup)?, &one_statement(sql)?)
}

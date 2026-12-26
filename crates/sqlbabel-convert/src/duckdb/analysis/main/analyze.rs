//! `analyze`: parse DuckDB SQL, then convert its one statement to BigQuery or refuse.

use crate::duckdb::analysis::_helpers::analyze_with::analyze_with;
use crate::duckdb::conversion::main::_convert_statement::convert_statement;
use crate::duckdb::conversion::models::{Converted, DuckdbOptions};
use sqlbabel_diagnostics::refusals::models::Refusal;

/// The BigQuery conversion of `sql`, which must be one DuckDB statement the parser reads whole, relying on what `options` allows.
pub fn analyze(sql: &str, options: DuckdbOptions) -> Result<Converted, Refusal> {
    analyze_with(sql, |statement| convert_statement(statement, options, None))
}

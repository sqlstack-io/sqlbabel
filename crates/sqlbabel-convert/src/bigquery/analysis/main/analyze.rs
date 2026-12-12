//! `analyze`: parse BigQuery GoogleSQL, then convert its one statement or refuse.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::analysis::_helpers::statements::one_statement;
use crate::bigquery::conversion::main::_convert_statement::convert_statement;
use crate::bigquery::conversion::models::Converted;

/// The DuckDB conversion of `sql`, which must be one BigQuery statement the parser reads whole.
pub fn analyze(sql: &str) -> Result<Converted, Refusal> {
    convert_statement(&one_statement(sql)?)
}

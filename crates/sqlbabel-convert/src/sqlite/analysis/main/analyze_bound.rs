//! `analyze_bound`: parse SQLite, then convert its one statement with its parameters bound, or refuse.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::analysis::_helpers::statement::one_statement;
use crate::sqlite::conversion::main::_convert_statement::convert_statement;
use crate::sqlite::conversion::models::Converted;

/// The DuckDB conversion of `sql`, which must be one SQLite statement the parser reads whole, each parameter marker it names bound in `bindings` to a literal, by its name or as `?N`; the literal's storage class is the parameter's, and each marker is DuckDB's `$n`, the literals in `parameters`.
pub fn analyze_bound(sql: &str, bindings: &[(String, String)]) -> Result<Converted, Refusal> {
    convert_statement(&one_statement(sql)?, sql, (bindings, false))
}

//! `analyze_inline`: parse SQLite, then convert its one statement with each parameter's value written in place, or refuse.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::analysis::_helpers::statement::one_statement;
use crate::sqlite::conversion::main::_convert_statement::convert_statement;
use crate::sqlite::conversion::models::Converted;

/// The DuckDB conversion of `sql`, which must be one SQLite statement the parser reads whole, each parameter marker it names bound in `bindings` to a literal, by its name or as `?N`; each marker is its literal, typed by its storage class, so the SQL runs as it is for those values only.
pub fn analyze_inline(sql: &str, bindings: &[(String, String)]) -> Result<Converted, Refusal> {
    convert_statement(&one_statement(sql)?, sql, (bindings, true))
}

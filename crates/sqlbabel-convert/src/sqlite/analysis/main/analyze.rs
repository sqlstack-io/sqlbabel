//! `analyze`: parse SQLite, then convert its one statement or refuse.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::analysis::main::analyze_bound::analyze_bound;
use crate::sqlite::conversion::models::Converted;

/// The DuckDB conversion of `sql`, which must be one SQLite statement the parser reads whole and name no parameter.
pub fn analyze(sql: &str) -> Result<Converted, Refusal> {
    analyze_bound(sql, &[])
}

//! `check_dialect_source`: what is wrong with some PostgreSQL or SQLite SQL before any schema or conversion.

use sqlbabel_diagnostics::diagnostics::main::diagnose::diagnose;
use sqlbabel_diagnostics::diagnostics::models::Diagnostic;

use crate::analysis::main::dialect_rejections::dialect_rejections;
use crate::analysis::models::RuleDialect;

/// The parse failure, or every registered rule of `dialect` the statements of `sql` break.
pub fn check_dialect_source(sql: &str, dialect: RuleDialect) -> Result<Vec<Diagnostic>, String> {
    let refusals = match dialect_rejections(sql, dialect) {
        Ok(refusals) => refusals,
        Err(Some(unparsed)) => vec![unparsed],
        Err(None) => return Err("the input holds no SQL statement".to_owned()),
    };
    Ok(diagnose(&refusals, sql))
}

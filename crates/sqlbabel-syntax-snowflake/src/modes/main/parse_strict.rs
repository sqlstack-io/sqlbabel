//! `parse_strict`: the statements of `sql`, refusing on any parse error or any byte no token covers.

use crate::modes::errors::StrictFailure;
use crate::parser::main::strict_statements::strict_statements;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::guard::models::ParseOptions;
use sqlbabel_syntax::tokens::models::{CallMode, Dialect};

/// The statements of `sql`, refusing on any parse error or uncovered byte; the instruction guard's entry.
#[inline(never)]
pub fn parse_strict(
    sql: &str,
    dialect: Dialect,
    options: &ParseOptions,
) -> Result<Vec<Expression>, StrictFailure> {
    strict_statements(sql, dialect, options, CallMode::Faithful).map(|(statements, _)| statements)
}

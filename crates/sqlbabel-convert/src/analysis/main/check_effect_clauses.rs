//! Check every statement before an effect converter splits setup and writes.

use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::analysis::main::check_clauses::check_clauses;

pub(crate) fn check_effect_clauses(
    setup: &[Expression],
    statements: &[Expression],
) -> Result<(), Refusal> {
    setup.iter().chain(statements).try_for_each(check_clauses)
}

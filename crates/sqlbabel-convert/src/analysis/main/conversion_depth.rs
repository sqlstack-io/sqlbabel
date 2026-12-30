//! The depth of a tree whose clauses are eligible for conversion.

use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::analysis::main::check_clauses::check_clauses;

pub(crate) fn conversion_depth(tree: &Expression) -> Result<usize, Refusal> {
    check_clauses(tree)?;
    Ok(tree.tree_depth())
}

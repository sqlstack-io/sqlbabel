//! The depth of a tree whose clauses are eligible for conversion.

use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_syntax::{Expression, ExpressionWalk};

pub(crate) fn conversion_depth(tree: &Expression) -> Result<usize, Refusal> {
    let (depth, clause) = tree.depth_and_clause();
    if let Some(clause) = clause {
        return Err(Refusal {
            construct: None,
            location: None,
            category: RefusalCategory::MissingRule,
            reason: format!("no conversion rule for {clause}"),
        });
    }
    Ok(depth)
}

//! Refuse syntax without conversion semantics before lowering a typed tree.

use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_syntax::{Expression, ExpressionWalk};

pub(crate) fn check_clauses(tree: &Expression) -> Result<(), Refusal> {
    if let Some(clause) = tree.parse_only_clause() {
        return Err(Refusal {
            construct: None,
            location: None,
            category: RefusalCategory::MissingRule,
            reason: format!("no conversion rule for {clause}"),
        });
    }
    Ok(())
}

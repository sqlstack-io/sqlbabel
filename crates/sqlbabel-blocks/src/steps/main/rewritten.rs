//! `rewritten`: a writer's input, each site the writer lowers replaced with a call of its step.

use crate::steps::_helpers::sites::rewriting::{occurrences, rendered};
use crate::steps::models::StepSite;

/// Replace each accepted site with a [`STEP_CALL`](crate::steps::constants::STEP_CALL) over its quoted id, recursively rewritten operands and guard messages. A missing operand keeps the original SQL. A missing guard does too, unless a literal operand proves the guard unreachable.
pub fn rewritten(sql: &str, sites: &[StepSite], lowers: impl Fn(&StepSite) -> bool) -> String {
    rendered(sql, 0..sql.len(), &occurrences(sql, sites, lowers))
}

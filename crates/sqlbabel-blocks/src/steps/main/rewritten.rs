//! `rewritten`: a writer's input, each site the writer lowers replaced with a call of its step.

use crate::steps::_helpers::sites::rewriting::{occurrences, rendered};
use crate::steps::models::StepSite;

/// `sql` with each span of a site whose step `lowers` accepts replaced with a call of [`STEP_CALL`](crate::steps::constants::STEP_CALL) over the quoted step id, the site's operands, each rewritten the same way, then each of the step's guard messages as the span's own raise quotes it. `sites` are those [`sites`](super::sites::sites) found in `sql`; a span missing one of its operands, or raising none of a guard's message outside its operands, keeps its SQL.
pub fn rewritten(sql: &str, sites: &[StepSite], lowers: impl Fn(&StepSite) -> bool) -> String {
    rendered(sql, 0..sql.len(), &occurrences(sql, sites, lowers))
}

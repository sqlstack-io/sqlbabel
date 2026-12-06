//! Claims the target branch's baseline makes that the head no longer does.

use crate::check::models::FormState;
use crate::report::_helpers::obligation_order::sorted_obligations;
use crate::report::models::{ReceiptDisagreements, Snapshot};

/// A state the checker claims: verified, or excluded by a current review.
pub(crate) fn claimed(state: Option<&FormState>) -> bool {
    matches!(state, Some(FormState::Verified | FormState::Excluded))
}

/// The target's claimed forms and satisfied obligations the head lost, and stale `lost_forms`.
pub(crate) fn lost_from_target(
    target: Option<&Snapshot>,
    head: &Snapshot,
    disagreements: &ReceiptDisagreements,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let stale: Vec<String> = disagreements
        .lost_forms
        .keys()
        .filter(|form| !head.forms.contains_key(*form) || claimed(head.forms.get(*form)))
        .cloned()
        .collect();
    let Some(target) = target else {
        return (Vec::new(), Vec::new(), stale);
    };
    let reasoned = |form: &str| disagreements.lost_forms.contains_key(form);
    let forms: Vec<String> = target
        .forms
        .iter()
        .filter(|(id, state)| claimed(Some(*state)) && !claimed(head.forms.get(*id)))
        .filter(|(id, _)| !reasoned(id))
        .map(|(id, _)| id.clone())
        .collect();
    let obligations: Vec<String> = sorted_obligations(
        target
            .satisfied_obligations
            .difference(&head.satisfied_obligations)
            .filter(|id| {
                head.required_obligations
                    .as_ref()
                    .is_none_or(|required| required.contains(*id))
            })
            .filter(|id| !id.rsplit_once('.').is_some_and(|(form, _)| reasoned(form))),
    );
    (forms, obligations, stale)
}

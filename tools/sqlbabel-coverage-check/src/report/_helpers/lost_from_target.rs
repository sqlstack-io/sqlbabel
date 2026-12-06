//! Claims the target branch's baseline makes that the head no longer does.

use crate::check::models::FormState;
use crate::report::_helpers::obligation_order::sorted_obligations;
use crate::report::models::{ReceiptDisagreements, Snapshot};

/// The forms `target` claims that `head` does not, and the obligations `target` satisfies that
/// `head` still requires and does not satisfy, less those of a form `lost_forms` gives a reason for.
pub(crate) fn lost_from_target(
    target: &Snapshot,
    head: &Snapshot,
    disagreements: &ReceiptDisagreements,
) -> (Vec<String>, Vec<String>) {
    let reasoned = |form: &str| disagreements.lost_forms.contains_key(form);
    let claimed = |state: Option<&FormState>| {
        matches!(state, Some(FormState::Verified | FormState::Excluded))
    };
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
    (forms, obligations)
}

//! The case ids a receipt-disagreements file lists, and those the target branch's file does not.

use std::collections::{BTreeMap, BTreeSet};

use crate::report::models::ReceiptDisagreements;

/// Every case id one side of `disagreements` lists: each form's keys under the form.
pub(crate) fn listed(by_form: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for (form, keys) in by_form {
        for key in keys {
            ids.insert(format!("{form}.{key}"));
        }
    }
    ids
}

/// The case ids `disagreements` lists that the target branch's file does not; none without one.
pub(crate) fn added_disagreements(
    disagreements: &ReceiptDisagreements,
    target: Option<&ReceiptDisagreements>,
) -> Vec<String> {
    let Some(target) = target else {
        return Vec::new();
    };
    let mut target_ids: BTreeSet<String> = listed(&target.syntax_errors_accepted);
    target_ids.extend(listed(&target.parsed_cases_refused));
    target_ids.extend(target.other_receipts_contradicted.iter().cloned());
    let mut ids: BTreeSet<String> = listed(&disagreements.syntax_errors_accepted);
    ids.extend(listed(&disagreements.parsed_cases_refused));
    ids.extend(disagreements.other_receipts_contradicted.iter().cloned());
    ids.difference(&target_ids).cloned().collect()
}

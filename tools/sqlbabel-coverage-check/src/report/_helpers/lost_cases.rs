//! Receipts refused as syntax whose case the target branch judged and the head no longer has.

use std::collections::BTreeSet;

use crate::report::models::{ReceiptDisagreements, Snapshot};

/// The unlisted refusals whose judged case is now orphaned or adopted, the unproven former orphans, and the guard fields `base` lacks.
pub(crate) fn lost_cases(
    base: &Snapshot,
    target: &Snapshot,
    head: &Snapshot,
    disagreements: &ReceiptDisagreements,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    (
        reject_cases_removed(target, head, disagreements),
        former_orphans_unproven(target, head),
        baseline_fields_missing(base),
    )
}

/// The fields `base` lacks that these guards read, so they would be off.
fn baseline_fields_missing(base: &Snapshot) -> Vec<String> {
    [
        ("orphaned_refusals", base.orphaned_refusals.is_none()),
        (
            "adopted_former_orphans",
            base.adopted_former_orphans.is_none(),
        ),
        ("adopted_rows", base.adopted_rows.is_none()),
    ]
    .into_iter()
    .filter(|(_, missing)| *missing)
    .map(|(field, _)| field.to_owned())
    .collect()
}

/// Refusals whose case `target` judged, now orphaned or adopted in `head`, that `removed_cases` gives no reason for.
fn reject_cases_removed(
    target: &Snapshot,
    head: &Snapshot,
    disagreements: &ReceiptDisagreements,
) -> Vec<String> {
    let orphaned: BTreeSet<&String> = match (&target.orphaned_refusals, &head.orphaned_refusals) {
        (Some(orphaned), Some(refusals)) => refusals.difference(orphaned).collect(),
        _ => BTreeSet::new(),
    };
    let adopted: BTreeSet<&String> = head
        .adopted_rows
        .iter()
        .flatten()
        .filter(|id| {
            target.parsed_cases.contains(*id)
                || target.refused_cases.contains(*id)
                || target.syntax_error_cases_rejected.contains(*id)
                || target.syntax_error_cases_accepted.contains(*id)
        })
        .collect();
    orphaned
        .union(&adopted)
        .filter(|id| {
            disagreements
                .removed_cases
                .get(**id)
                .is_none_or(|reason| reason.trim().is_empty())
        })
        .map(|id| (*id).clone())
        .collect()
}

/// Rows `head` adopts as former orphans that `target` neither listed as orphaned nor had adopted.
fn former_orphans_unproven(target: &Snapshot, head: &Snapshot) -> Vec<String> {
    match &target.orphaned_refusals {
        Some(orphaned) => head
            .adopted_former_orphans
            .iter()
            .flatten()
            .filter(|id| {
                !orphaned.contains(*id)
                    && !target
                        .adopted_former_orphans
                        .as_ref()
                        .is_some_and(|adopted| adopted.contains(*id))
            })
            .cloned()
            .collect(),
        None => Vec::new(),
    }
}

//! Whether one statement's or form's change from the baseline regresses.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use crate::results::models::{
    ObligationState, ResultState, ResultsBaseline, ResultsDiff, StatementOutcome,
};

/// Whether a change from the old value or none to the new or none regresses.
pub(crate) type Regresses<T> = fn(Option<T>, Option<T>) -> bool;

/// A statement drops out of matching, or newly differs.
pub(crate) fn statement_regresses(
    base: Option<StatementOutcome>,
    head: Option<StatementOutcome>,
) -> bool {
    let was_matching = base.is_some_and(StatementOutcome::matches);
    let differs = head == Some(StatementOutcome::Differs) && base != head;
    let lost_exactness = base == Some(StatementOutcome::Matching)
        && head == Some(StatementOutcome::MatchingWithinUlps);
    (was_matching && !head.is_some_and(StatementOutcome::matches)) || lost_exactness || differs
}

/// The statements leaving matching for exactly their signed declared-refusal group's raise, as the head records it.
pub(crate) fn declared_moves<'a>(
    base: &ResultsBaseline,
    head: &'a ResultsBaseline,
) -> BTreeSet<&'a str> {
    head.declared_refusals
        .iter()
        .filter(|key| {
            head.statements.get(*key) == Some(&StatementOutcome::DeclaredDivergence)
                && base
                    .statements
                    .get(*key)
                    .copied()
                    .is_some_and(StatementOutcome::matches)
        })
        .map(String::as_str)
        .collect()
}

/// A form drops out of matching, newly differs, drops from exact (with or without declared refusals) to within ULPs, or leaves matching with declared refusals for anything but matching. Matching to matching with declared refusals does not regress: a form takes that state only when every statement it sets aside raises the divergence its group names, in a group a reviewer signed, and its other statements all match exactly.
pub(crate) fn form_regresses(base: Option<ResultState>, head: Option<ResultState>) -> bool {
    let matching = |state: Option<ResultState>| {
        matches!(
            state,
            Some(ResultState::Matching | ResultState::MatchingWithinUlps)
        )
    };
    let declared =
        |state: Option<ResultState>| state == Some(ResultState::MatchingWithDeclaredRefusals);
    let differs = head == Some(ResultState::Differs) && base != head;
    let lost_exactness = matches!(
        base,
        Some(ResultState::Matching | ResultState::MatchingWithDeclaredRefusals)
    ) && head == Some(ResultState::MatchingWithinUlps);
    let lost_declared = declared(base) && !declared(head) && !matching(head);
    let signed_move = base == Some(ResultState::Matching) && declared(head);
    (matching(base) && !matching(head) && !signed_move)
        || lost_exactness
        || lost_declared
        || differs
}

/// Obligation changes: a met one stops being met, unless the head lists its citation as unreached, or any is dropped that `retired` does not list.
pub(crate) fn compare_obligations(
    (base, head): (
        &BTreeMap<String, ObligationState>,
        &BTreeMap<String, ObligationState>,
    ),
    (retired, listed): (&BTreeSet<String>, &BTreeSet<&str>),
) -> ResultsDiff {
    let mut diff = ResultsDiff::default();
    let keys: BTreeSet<&String> = base.keys().chain(head.keys()).collect();
    for key in keys {
        let (before, after) = (base.get(key).copied(), head.get(key).copied());
        if before == after {
            continue;
        }
        let line = format!("obligation {key}: {before:?} -> {after:?}");
        let regresses = match after {
            None => !retired.contains(key.as_str()),
            Some(after) => {
                before == Some(ObligationState::Met)
                    && after != ObligationState::Met
                    && !listed.contains(key.as_str())
            }
        };
        match regresses {
            true => diff.regressions.push(line),
            false => diff.changes.push(line),
        }
    }
    diff
}

/// Each changed key of one kind, as a regression or another change.
pub(crate) fn compare<T: Copy + PartialEq + Debug>(
    label: &str,
    (base, head): (&BTreeMap<String, T>, &BTreeMap<String, T>),
    regresses: Regresses<T>,
) -> ResultsDiff {
    let mut diff = ResultsDiff::default();
    let keys: BTreeSet<&String> = base.keys().chain(head.keys()).collect();
    for key in keys {
        let (before, after) = (base.get(key).copied(), head.get(key).copied());
        if before == after {
            continue;
        }
        let line = format!("{label} {key}: {before:?} -> {after:?}");
        match regresses(before, after) {
            true => diff.regressions.push(line),
            false => diff.changes.push(line),
        }
    }
    diff
}

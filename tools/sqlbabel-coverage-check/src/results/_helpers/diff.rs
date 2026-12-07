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

/// The statement keys of each move `moved` lists that holds, old and new, and the diff of every entry whose old key the base records: a change for a move that holds, and a regression for one breaking a rule. A move holds when the head no longer records the old key, records the new key with the base's outcome of the old one, and the base did not record the new key. An entry whose old key the base does not record, such as against a baseline already re-recorded, does nothing.
pub(crate) fn statement_moves<'a>(
    base: &ResultsBaseline,
    head: &ResultsBaseline,
    moved: &'a BTreeMap<String, String>,
) -> (BTreeSet<&'a str>, ResultsDiff) {
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    let mut diff = ResultsDiff::default();
    for (from, to) in moved {
        let Some(before) = base.statements.get(from) else {
            continue;
        };
        let broken = [
            (
                head.statements.contains_key(from),
                "the head still records the old key",
            ),
            (
                !head.statements.contains_key(to),
                "the head does not record the new key",
            ),
            (
                head.statements.get(to).is_some_and(|after| after != before),
                "the head records the new key with another outcome",
            ),
            (
                base.statements.contains_key(to),
                "the base already records the new key",
            ),
        ];
        let reasons: Vec<&str> = broken
            .iter()
            .filter(|(breaks, _)| *breaks)
            .map(|(_, reason)| *reason)
            .collect();
        match reasons.is_empty() {
            true => {
                keys.extend([from.as_str(), to.as_str()]);
                diff.changes
                    .push(format!("statement {from}: moved to {to}, {before:?}"));
            }
            false => diff.regressions.push(format!(
                "statement {from}: listed as moved to {to}, but {}",
                reasons.join(", ")
            )),
        }
    }
    (keys, diff)
}

/// The base's statements the head's signed retirements drop, and the diff of every retired key: a change for each one newly retired or dropped, and a regression for each one the head records again or no longer retires. A retired key stays retired for good, so no later statement may take it.
pub(crate) fn statement_retirements<'a>(
    base: &'a ResultsBaseline,
    head: &ResultsBaseline,
) -> (BTreeSet<&'a str>, ResultsDiff) {
    let mut diff = ResultsDiff::default();
    let retired: BTreeSet<&String> = base
        .retired_statements
        .iter()
        .chain(&head.retired_statements)
        .collect();
    for key in retired {
        if head.statements.contains_key(key) {
            diff.regressions.push(format!(
                "statement {key}: recorded with a retired key; a retired key is never reused"
            ));
        }
        if !head.retired_statements.contains(key) {
            diff.regressions.push(format!(
                "retired statement {key}: no longer retired; a retired key stays listed"
            ));
        } else if !base.retired_statements.contains(key) {
            diff.changes
                .push(format!("retired statement {key}: newly retired"));
        }
    }
    let dropped: BTreeSet<&str> = base
        .statements
        .keys()
        .filter(|key| head.retired_statements.contains(*key) && !head.statements.contains_key(*key))
        .map(String::as_str)
        .collect();
    diff.changes.extend(dropped.iter().map(|key| {
        format!(
            "statement {key}: {:?} -> None, for a signed retired statement",
            base.statements.get(*key)
        )
    }));
    (dropped, diff)
}

/// The statements' diff: each listed move and signed retirement, then every other change, and a line for each statement leaving matching for its signed declared-refusal group's raise.
pub(crate) fn statement_diff(
    base: &ResultsBaseline,
    head: &ResultsBaseline,
    moved: &BTreeMap<String, String>,
) -> (Vec<String>, ResultsDiff) {
    let moves = declared_moves(base, head);
    let (relocated, relocations) = statement_moves(base, head, moved);
    let (withdrawn, retirements) = statement_retirements(base, head);
    let undeclared = |statements: &BTreeMap<String, StatementOutcome>| {
        statements
            .iter()
            .filter(|(key, _)| {
                !moves.contains(key.as_str())
                    && !relocated.contains(key.as_str())
                    && !withdrawn.contains(key.as_str())
            })
            .map(|(key, outcome)| (key.clone(), *outcome))
            .collect::<BTreeMap<String, StatementOutcome>>()
    };
    let others = compare(
        "statement",
        (&undeclared(&base.statements), &undeclared(&head.statements)),
        statement_regresses,
    );
    let declared: Vec<String> = moves
        .iter()
        .map(|key| {
            let before = base.statements.get(*key);
            format!("statement {key}: {before:?} -> Some(DeclaredDivergence)")
        })
        .collect();
    let diff = ResultsDiff {
        regressions: [
            relocations.regressions,
            retirements.regressions,
            others.regressions,
        ]
        .concat(),
        changes: [relocations.changes, retirements.changes, others.changes].concat(),
        ..ResultsDiff::default()
    };
    (declared, diff)
}

/// The forms the head's signed corrected forms excuse, a line for each entry that is inert, and a regression for each entry whose form the head records in another state than the entry's head state. An entry excuses its form only when the base records exactly the entry's base state and the head exactly its head state, and that head state is fail-closed: refused or not translatable. An entry whose base state the base does not record, as against a baseline already re-recorded, excuses nothing and is reported for deleting. An entry whose form has left its head state, as once a rule makes it match, fails, so the change that moves the form deletes it.
pub(crate) fn corrected_moves<'a>(
    base: &ResultsBaseline,
    head: &'a ResultsBaseline,
) -> (BTreeSet<&'a str>, Vec<String>, Vec<String>) {
    let mut excused: BTreeSet<&str> = BTreeSet::new();
    let mut inert: Vec<String> = Vec::new();
    let mut stale: Vec<String> = Vec::new();
    for entry in &head.corrected_forms {
        let at_head = head.forms.get(&entry.form);
        if at_head != Some(&entry.head) {
            stale.push(format!(
                "corrected form {}: listed to {:?}, but the head records {at_head:?}; delete the entry",
                entry.form, entry.head
            ));
        }
        let at_base = base.forms.get(&entry.form);
        if at_base != Some(&entry.base) {
            inert.push(format!(
                "corrected form {}: listed from {:?}, but the base records {at_base:?}, so it excuses nothing; delete it once the target's baseline records the move",
                entry.form, entry.base
            ));
            continue;
        }
        let fail_closed = matches!(
            entry.head,
            ResultState::Refused | ResultState::NotTranslatable
        );
        if fail_closed && at_head == Some(&entry.head) {
            excused.insert(entry.form.as_str());
        }
    }
    (excused, inert, stale)
}

/// The forms leaving matching for not translatable through a group signed at the head that did not list them at the base: a reviewer judged them untranslatable, which is no regression.
pub(crate) fn newly_not_translatable<'a>(
    base: &ResultsBaseline,
    head: &'a ResultsBaseline,
) -> BTreeSet<&'a str> {
    head.not_translatable
        .iter()
        .filter(|(form, group)| {
            base.forms.get(*form) == Some(&ResultState::Matching)
                && head.forms.get(*form) == Some(&ResultState::NotTranslatable)
                && base.not_translatable.get(*form) != Some(*group)
        })
        .map(|(form, _)| form.as_str())
        .collect()
}

/// Each form whose signed not-translatable listing differs between `base` and `head`: a change, so the committed baseline keeps the listings the next diff reads.
pub(crate) fn listing_changes(
    base: &BTreeMap<String, String>,
    head: &BTreeMap<String, String>,
) -> Vec<String> {
    let forms: BTreeSet<&String> = base.keys().chain(head.keys()).collect();
    forms
        .into_iter()
        .filter(|form| base.get(*form) != head.get(*form))
        .map(|form| {
            format!(
                "not-translatable listing {form}: {:?} -> {:?}",
                base.get(form),
                head.get(form)
            )
        })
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

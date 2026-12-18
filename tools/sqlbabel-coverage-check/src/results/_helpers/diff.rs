//! Whether one statement's or form's change from the baseline regresses.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use crate::formats::main::content_sha256::content_sha256;
use crate::results::models::{
    ObligationState, ResultState, ResultsBaseline, ResultsDiff, RuleChange, StatementOutcome,
};

/// Whether a change from the old value or none to the new or none regresses.
pub(crate) type Regresses<T> = fn(Option<T>, Option<T>) -> bool;

/// A statement drops out of matching, or newly differs.
pub(crate) fn statement_regresses(
    base: Option<StatementOutcome>,
    head: Option<StatementOutcome>,
) -> bool {
    if base == Some(StatementOutcome::MatchingWithOptIn) {
        return !matches!(
            head,
            Some(StatementOutcome::MatchingWithOptIn | StatementOutcome::Matching)
        );
    }
    let was_matching = base.is_some_and(StatementOutcome::matches);
    let differs = head == Some(StatementOutcome::Differs) && base != head;
    let lost_exactness = base == Some(StatementOutcome::Matching)
        && head == Some(StatementOutcome::MatchingWithinUlps);
    (was_matching && !head.is_some_and(StatementOutcome::matches)) || lost_exactness || differs
}

/// The statements leaving matching for exactly their signed declared-refusal group's raise, or for exactly their signed declared convert-refusal group's refusal, as the head records it.
pub(crate) fn declared_moves<'a>(
    base: &ResultsBaseline,
    head: &'a ResultsBaseline,
) -> BTreeSet<&'a str> {
    let lands = |keys: &'a BTreeSet<String>, outcome: StatementOutcome| {
        keys.iter()
            .filter(move |key| head.statements.get(*key) == Some(&outcome))
    };
    lands(
        &head.declared_refusals,
        StatementOutcome::DeclaredDivergence,
    )
    .chain(lands(
        &head.declared_convert_refusals,
        StatementOutcome::Refused,
    ))
    .filter(|key| {
        base.statements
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

/// The statements' diff: each listed move and signed retirement, then every other change, and a line for each statement leaving matching for its signed declared-refusal group's raise or its signed declared convert-refusal group's refusal.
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
            let (before, after) = (base.statements.get(*key), head.statements.get(*key));
            format!("statement {key}: {before:?} -> {after:?}")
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

/// The forms the head's signed corrected forms excuse, a line for each entry that is inert, and a regression for each entry whose form the head records in another state than the entry's head state. An entry excuses its form only when the base records exactly the entry's base state and the head exactly its head state, and that head state is fail-closed: refused, not translatable, or unmet obligations, which credit nothing. An entry whose base state the base does not record, as against a baseline already re-recorded, excuses nothing and is reported for deleting. An entry whose form has left its head state, as once a rule makes it match, fails, so the change that moves the form deletes it.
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
            ResultState::Refused | ResultState::NotTranslatable | ResultState::UnmetObligations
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
    if base == Some(ResultState::MatchingWithOptIn) {
        return !matches!(
            head,
            Some(ResultState::MatchingWithOptIn | ResultState::Matching)
        );
    }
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

/// Obligation changes: a met one stops being met, unless the head lists its citation as unreached or it becomes a declared refusal `declared` names, one whose every credited case left matching for its signed group in this change; or any is dropped that `retired` does not list.
pub(crate) fn compare_obligations(
    (base, head): (
        &BTreeMap<String, ObligationState>,
        &BTreeMap<String, ObligationState>,
    ),
    (retired, listed, declared): (&BTreeSet<String>, &BTreeSet<&str>, &BTreeSet<&str>),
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
                let declared_move =
                    after == ObligationState::DeclaredRefusal && declared.contains(key.as_str());
                before == Some(ObligationState::Met)
                    && after != ObligationState::Met
                    && !declared_move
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

/// The SHA-256 of `baseline` as `results-baseline.json` records it.
pub(crate) fn baseline_sha256(baseline: &ResultsBaseline) -> String {
    let text = serde_json::to_string_pretty(baseline).unwrap_or_default() + "\n";
    content_sha256(text.as_bytes())
}

/// The obligations' diff, with the head's signed rule change applied to it and to `forms`, then the rule change's inert entries and broken ones.
pub(crate) fn obligation_diff(
    (base, head): (&ResultsBaseline, &ResultsBaseline),
    listed: &BTreeSet<&str>,
    forms: &mut ResultsDiff,
) -> (ResultsDiff, Vec<String>, Vec<String>) {
    let moves = declared_moves(base, head);
    let declared: BTreeSet<&str> = head
        .declared_obligation_cases
        .iter()
        .filter(|(_, cases)| all_moved(cases, &moves))
        .map(|(obligation, _)| obligation.as_str())
        .collect();
    let mut obligations = compare_obligations(
        (&base.obligations, &head.obligations),
        (&head.retired, listed, &declared),
    );
    let (inert, broken) = apply_rule_change((base, head), [forms, &mut obligations]);
    (obligations, inert, broken)
}

/// Whether `cases` is not empty and each of them is in `moves`, the statements leaving matching for their signed group in this change.
fn all_moved(cases: &BTreeSet<String>, moves: &BTreeSet<&str>) -> bool {
    !cases.is_empty() && cases.iter().all(|case| moves.contains(case.as_str()))
}

/// Applies the head's signed rule change naming exactly `base` and `head`: every obligation and form regression in `moved` becomes a change. Returns a line for each entry naming other baselines, which excuses nothing, and a regression for each naming these whose move breaks a rule.
fn apply_rule_change(
    (base, head): (&ResultsBaseline, &ResultsBaseline),
    moved: [&mut ResultsDiff; 2],
) -> (Vec<String>, Vec<String>) {
    let (base_sha256, head_sha256) = (baseline_sha256(base), baseline_sha256(head));
    let mut inert: Vec<String> = Vec::new();
    let mut broken: Vec<String> = Vec::new();
    let mut applied: Option<&str> = None;
    for entry in &head.rule_changes {
        if entry.base_sha256 != base_sha256 || entry.head_sha256 != head_sha256 {
            inert.push(format!(
                "rule change {}: names the baselines {} -> {}, not {base_sha256} -> {head_sha256}, so it excuses nothing; delete it once the target's baseline records the change",
                entry.id, entry.base_sha256, entry.head_sha256
            ));
            continue;
        }
        let reasons = rule_change_breaks(base, head, entry);
        match reasons.is_empty() {
            true => applied = Some(entry.id.as_str()),
            false => broken.push(format!("rule change {}: {}", entry.id, reasons.join(", "))),
        }
    }
    if let Some(id) = applied {
        for diff in moved {
            let excused = std::mem::take(&mut diff.regressions);
            diff.changes.extend(
                excused
                    .into_iter()
                    .map(|line| format!("{line}, for signed rule change {id}")),
            );
        }
    }
    (inert, broken)
}

/// Why `entry`'s move from `base` to `head` breaks the rules of a rule change: a statement's outcome or another recorded list changes, an obligation moves other than from met to unmet or a form other than from matching (with or without declared refusals) to unmet obligations, or any of the three counts is not the entry's.
fn rule_change_breaks(
    base: &ResultsBaseline,
    head: &ResultsBaseline,
    entry: &RuleChange,
) -> Vec<String> {
    let rest = |baseline: &ResultsBaseline| ResultsBaseline {
        statements: BTreeMap::new(),
        forms: BTreeMap::new(),
        obligations: BTreeMap::new(),
        corrected_forms: Vec::new(),
        rule_changes: Vec::new(),
        declared_convert_refusals: BTreeSet::new(),
        declared_obligation_cases: BTreeMap::new(),
        ..baseline.clone()
    };
    let obligations = allowed_moves((&base.obligations, &head.obligations), |before, after| {
        before == Some(ObligationState::Met) && after == Some(ObligationState::Unmet)
    });
    let moved = |from: ResultState| {
        forms_moving((&base.forms, &head.forms), |before, after| {
            before == Some(from) && after == Some(ResultState::UnmetObligations)
        })
    };
    let (forms, declared_forms) = (
        moved(ResultState::Matching),
        moved(ResultState::MatchingWithDeclaredRefusals),
    );
    let other_forms = allowed_moves((&base.forms, &head.forms), |before, after| {
        matches!(
            before,
            Some(ResultState::Matching | ResultState::MatchingWithDeclaredRefusals)
        ) && after == Some(ResultState::UnmetObligations)
    })
    .is_none();
    [
        (
            base.statements != head.statements,
            "a statement's outcome changes".to_owned(),
        ),
        (
            rest(base) != rest(head),
            "a recorded list other than obligations and forms changes".to_owned(),
        ),
        (
            obligations != Some(entry.obligations),
            format!(
                "it names {} obligations moving from met to unmet, the measure moves {obligations:?} (None when any moves otherwise)",
                entry.obligations
            ),
        ),
        (
            other_forms,
            "a form moves other than from matching, with or without declared refusals, to unmet obligations".to_owned(),
        ),
        (
            forms != entry.forms,
            format!(
                "it names {} forms moving from matching to unmet obligations, the measure moves {forms}",
                entry.forms
            ),
        ),
        (
            declared_forms != entry.declared_forms,
            format!(
                "it names {} forms moving from matching with declared refusals to unmet obligations, the measure moves {declared_forms}",
                entry.declared_forms
            ),
        ),
    ]
    .into_iter()
    .filter(|(breaks, _)| *breaks)
    .map(|(_, reason)| reason)
    .collect()
}

/// How many forms change between `base` and `head` in the way `only` accepts.
fn forms_moving(
    (base, head): (
        &BTreeMap<String, ResultState>,
        &BTreeMap<String, ResultState>,
    ),
    only: impl Fn(Option<ResultState>, Option<ResultState>) -> bool,
) -> usize {
    let keys: BTreeSet<&String> = base.keys().chain(head.keys()).collect();
    keys.into_iter()
        .filter(|key| only(base.get(*key).copied(), head.get(*key).copied()))
        .count()
}

/// How many keys change between `base` and `head`, or none when any change is not `allowed`.
fn allowed_moves<T: Copy + PartialEq>(
    (base, head): (&BTreeMap<String, T>, &BTreeMap<String, T>),
    allowed: fn(Option<T>, Option<T>) -> bool,
) -> Option<usize> {
    let keys: BTreeSet<&String> = base.keys().chain(head.keys()).collect();
    let changed: Vec<(Option<T>, Option<T>)> = keys
        .into_iter()
        .map(|key| (base.get(key).copied(), head.get(key).copied()))
        .filter(|(before, after)| before != after)
        .collect();
    changed
        .iter()
        .all(|(before, after)| allowed(*before, *after))
        .then_some(changed.len())
}

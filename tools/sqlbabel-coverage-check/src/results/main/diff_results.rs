//! `diff_results`: a baseline against a later one; drops out of matching or into differs regress, unless a signed declared refusal or a listed unreached citation accounts for the drop.

use std::collections::{BTreeMap, BTreeSet};

use crate::results::_helpers::diff::{
    compare, compare_obligations, declared_moves, form_regresses, statement_regresses,
};
use crate::results::models::{ResultState, ResultsBaseline, ResultsDiff, StatementOutcome};

/// How `head` differs from `base`; any regression fails the gate, any change needs a new baseline.
pub fn diff_results(base: &ResultsBaseline, head: &ResultsBaseline) -> ResultsDiff {
    let moves = declared_moves(base, head);
    let undeclared = |statements: &BTreeMap<String, StatementOutcome>| {
        statements
            .iter()
            .filter(|(key, _)| !moves.contains(key.as_str()))
            .map(|(key, outcome)| (key.clone(), *outcome))
            .collect::<BTreeMap<String, StatementOutcome>>()
    };
    let statements = compare(
        "statement",
        (&undeclared(&base.statements), &undeclared(&head.statements)),
        statement_regresses,
    );
    let listed_obligations: BTreeSet<&str> = head
        .unreached_citations
        .iter()
        .flatten()
        .filter_map(|citation| citation.split_once(' ').map(|(obligation, _)| obligation))
        .collect();
    let excused = excused_forms(head, &listed_obligations);
    let unexcused = |forms: &BTreeMap<String, ResultState>| {
        forms
            .iter()
            .filter(|(form, _)| !excused.contains(form.as_str()))
            .map(|(form, state)| (form.clone(), *state))
            .collect::<BTreeMap<String, ResultState>>()
    };
    let mut forms = compare(
        "form",
        (&unexcused(&base.forms), &unexcused(&head.forms)),
        form_regresses,
    );
    forms.changes.extend(
        excused
            .iter()
            .filter(|form| base.forms.get(**form) != head.forms.get(**form))
            .map(|form| {
                format!(
                    "form {form}: {:?} -> {:?}, for a listed unreached citation",
                    base.forms.get(*form),
                    head.forms.get(*form)
                )
            }),
    );
    let obligations = compare_obligations(
        (&base.obligations, &head.obligations),
        (&head.retired, &listed_obligations),
    );
    let listed: Vec<String> = match &base.unreached_citations {
        Some(before) => head
            .unreached_citations
            .iter()
            .flatten()
            .filter(|citation| !before.contains(*citation))
            .map(|citation| format!("unreached citation {citation}: listed since the target; the list may only shrink"))
            .collect(),
        None => Vec::new(),
    };
    let dropped: Vec<String> = match (&base.unreached_citations, &head.unreached_citations) {
        (Some(before), Some(after)) => before
            .difference(after)
            .map(|citation| format!("unreached citation {citation}: no longer listed"))
            .collect(),
        _ => Vec::new(),
    };
    ResultsDiff {
        regressions: [
            statements.regressions,
            forms.regressions,
            obligations.regressions,
            listed,
        ]
        .concat(),
        declared: moves
            .iter()
            .map(|key| {
                let before = base.statements.get(*key);
                format!("statement {key}: {before:?} -> Some(DeclaredDivergence)")
            })
            .collect(),
        changes: [
            statements.changes,
            forms.changes,
            obligations.changes,
            dropped,
        ]
        .concat(),
    }
}

/// The forms whose obligations go unmet in `head` for a citation it lists as unreached: leaving matching for that is the list's doing, which may only shrink, not a regression; an obligation going unmet for any other reason still regresses.
fn excused_forms<'a>(head: &'a ResultsBaseline, listed: &BTreeSet<&str>) -> BTreeSet<&'a str> {
    head.forms
        .iter()
        .filter(|(form, state)| {
            **state == ResultState::UnmetObligations
                && listed.iter().any(|obligation| {
                    obligation
                        .rsplit_once('.')
                        .is_some_and(|(owner, _)| owner == form.as_str())
                })
        })
        .map(|(form, _)| form.as_str())
        .collect()
}

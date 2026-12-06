//! `diff_results`: a baseline against a later one; drops out of matching or into differs regress, unless a signed declared refusal, a listed unreached citation or a signed corrected form accounts for the drop.

use std::collections::{BTreeMap, BTreeSet};

use crate::results::_helpers::diff::{
    compare, compare_obligations, corrected_moves, declared_moves, form_regresses,
    newly_not_translatable, statement_moves, statement_regresses,
};
use crate::results::models::{
    ObligationState, ResultState, ResultsBaseline, ResultsDiff, StatementOutcome,
};

/// How `head` differs from `base`, reading each statement `moved` lists from its old key to its new one; any regression fails the gate, any change needs a new baseline.
pub fn diff_results(
    base: &ResultsBaseline,
    head: &ResultsBaseline,
    moved: &BTreeMap<String, String>,
) -> ResultsDiff {
    let moves = declared_moves(base, head);
    let (relocated, relocations) = statement_moves(base, head, moved);
    let undeclared = |statements: &BTreeMap<String, StatementOutcome>| {
        statements
            .iter()
            .filter(|(key, _)| !moves.contains(key.as_str()) && !relocated.contains(key.as_str()))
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
        .filter_map(|citation| citation.split_once(' '))
        .map(|(obligation, _)| obligation)
        .collect();
    let mut excused = excused_forms(head, &listed_obligations);
    excused.extend(newly_not_translatable(base, head));
    let (corrected, inert, stale) = corrected_moves(base, head);
    let unexcused = |forms: &BTreeMap<String, ResultState>| {
        forms
            .iter()
            .filter(|(form, _)| {
                !excused.contains(form.as_str()) && !corrected.contains(form.as_str())
            })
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
                    "form {form}: {:?} -> {:?}, for a listed unreached citation or a signed not-translatable group",
                    base.forms.get(*form),
                    head.forms.get(*form)
                )
            }),
    );
    forms
        .changes
        .extend(corrected.difference(&excused).map(|form| {
            format!(
                "form {form}: {:?} -> {:?}, for a signed corrected form",
                base.forms.get(*form),
                head.forms.get(*form)
            )
        }));
    let obligations = compare_obligations(
        (&base.obligations, &head.obligations),
        (&head.retired, &listed_obligations),
    );
    let (listed, dropped) = shrink_only(
        "unreached citation",
        (&base.unreached_citations, &head.unreached_citations),
    );
    let (unsigned, signed) = shrink_only(
        "unsigned sign-off",
        (&base.unsigned_signoffs, &head.unsigned_signoffs),
    );
    let listings = listing_changes(&base.not_translatable, &head.not_translatable);
    ResultsDiff {
        regressions: [
            relocations.regressions,
            statements.regressions,
            forms.regressions,
            obligations.regressions,
            listed,
            unsigned,
            stale,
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
            relocations.changes,
            statements.changes,
            forms.changes,
            obligations.changes,
            dropped,
            signed,
            listings,
        ]
        .concat(),
        inert,
    }
}

/// Each form whose signed not-translatable listing differs between `base` and `head`: a change, so the committed baseline keeps the listings the next diff reads.
fn listing_changes(base: &BTreeMap<String, String>, head: &BTreeMap<String, String>) -> Vec<String> {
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

/// The forms whose obligations go unmet in `head` only for citations it lists as unreached: leaving matching for that is the list's doing, which may only shrink, not a regression. A form with any other unmet obligation, such as one added unmet in the same change, is not excused.
fn excused_forms<'a>(head: &'a ResultsBaseline, listed: &BTreeSet<&str>) -> BTreeSet<&'a str> {
    fn owner(obligation: &str) -> Option<&str> {
        obligation.rsplit_once('.').map(|(owner, _)| owner)
    }
    let owners: BTreeSet<&str> = listed
        .iter()
        .filter_map(|obligation| owner(obligation))
        .collect();
    let unlisted_unmet: BTreeSet<&str> = head
        .obligations
        .iter()
        .filter(|(obligation, state)| {
            **state == ObligationState::Unmet && !listed.contains(obligation.as_str())
        })
        .filter_map(|(obligation, _)| owner(obligation))
        .collect();
    head.forms
        .iter()
        .filter(|(form, state)| {
            **state == ResultState::UnmetObligations
                && owners.contains(form.as_str())
                && !unlisted_unmet.contains(form.as_str())
        })
        .map(|(form, _)| form.as_str())
        .collect()
}

/// A list that may only shrink, as the base and the head record it: a regression for each entry the head adds, and a change for each it drops. A list the base does not record yet gives neither.
fn shrink_only(
    label: &str,
    (base, head): (&Option<BTreeSet<String>>, &Option<BTreeSet<String>>),
) -> (Vec<String>, Vec<String>) {
    let Some(before) = base else {
        return (Vec::new(), Vec::new());
    };
    let added: Vec<String> = head
        .iter()
        .flatten()
        .filter(|entry| !before.contains(*entry))
        .map(|entry| format!("{label} {entry}: listed since the target; the list may only shrink"))
        .collect();
    let dropped: Vec<String> = match head {
        Some(after) => before
            .difference(after)
            .map(|entry| format!("{label} {entry}: no longer listed"))
            .collect(),
        None => Vec::new(),
    };
    (added, dropped)
}

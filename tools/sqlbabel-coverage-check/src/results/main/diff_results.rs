//! `diff_results`: a baseline against a later one; drops out of matching or into differs regress, unless a signed declared refusal accounts for the drop.

use std::collections::BTreeMap;

use crate::results::_helpers::diff::{
    compare, compare_obligations, declared_moves, form_regresses, statement_regresses,
};
use crate::results::models::{ResultsBaseline, ResultsDiff, StatementOutcome};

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
    let forms = compare("form", (&base.forms, &head.forms), form_regresses);
    let obligations = compare_obligations((&base.obligations, &head.obligations), &head.retired);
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

//! Each form's state from its linked statements, and the tallies by family.

use std::collections::{BTreeMap, BTreeSet};

use crate::results::models::{
    FormResult, FormTally, RecordedStatement, ResultState, StatementOutcome, StatementTally,
};

/// A form's state: listed, differs, refused or pending, then matching only with every obligation met; `declared` says some statement of a signed-off declared-refusal group was set aside from `outcomes`, which turns an exact match into `MatchingWithDeclaredRefusals`; a match within ULPs stays `MatchingWithinUlps`, so it never passes for exact.
pub(crate) fn form_state(
    listed: bool,
    (outcomes, declared): (&[StatementOutcome], bool),
    obligations_met: Option<bool>,
) -> ResultState {
    let state = undeclared_state(listed, outcomes, obligations_met);
    match state {
        ResultState::Matching if declared => ResultState::MatchingWithDeclaredRefusals,
        state => state,
    }
}

/// A form's state from `outcomes` alone.
fn undeclared_state(
    listed: bool,
    outcomes: &[StatementOutcome],
    obligations_met: Option<bool>,
) -> ResultState {
    if listed {
        return ResultState::NotTranslatable;
    }
    if outcomes.is_empty() {
        return ResultState::Unmeasured;
    }
    if outcomes.contains(&StatementOutcome::Differs) {
        return ResultState::Differs;
    }
    if outcomes
        .iter()
        .any(|outcome| outcome.refused() || !outcome.recorded())
    {
        return ResultState::Refused;
    }
    let exact = outcomes.contains(&StatementOutcome::Matching);
    let within_ulps = outcomes.contains(&StatementOutcome::MatchingWithinUlps);
    let within_estimate = outcomes.contains(&StatementOutcome::MatchingWithinEstimate);
    match (exact || within_ulps || within_estimate, obligations_met) {
        (true, Some(true)) if within_estimate => ResultState::MatchingWithinEstimate,
        (true, Some(true)) if !within_ulps => ResultState::Matching,
        (true, Some(true)) => ResultState::MatchingWithinUlps,
        (true, Some(false)) => ResultState::UnmetObligations,
        (true, None) => ResultState::NoObligations,
        (false, _) => ResultState::SyntaxOnly,
    }
}

/// One form's result from the statements linked to it; `refusing` says an obligation of it is a declared refusal, which keeps it from matching outright.
pub(crate) fn form_result(
    (id, family): (&str, &str),
    listed: bool,
    (linked, accepted): (&[&RecordedStatement], &BTreeSet<&str>),
    (unmet_obligations, declared, refusing): (Vec<String>, bool, bool),
) -> FormResult {
    let outcomes: Vec<StatementOutcome> =
        linked.iter().map(|statement| statement.outcome).collect();
    let counted: Vec<StatementOutcome> = linked
        .iter()
        .filter(|statement| !accepted.contains(statement.reference.as_str()))
        .map(|statement| statement.outcome)
        .collect();
    let codes: BTreeSet<String> = linked
        .iter()
        .filter(|statement| statement.outcome.refused())
        .flat_map(|statement| statement.codes.iter().cloned())
        .collect();
    FormResult {
        id: id.to_owned(),
        family: family.to_owned(),
        state: form_state(
            listed,
            (&counted, refusing || counted.len() < outcomes.len()),
            declared.then_some(unmet_obligations.is_empty()),
        ),
        statements: linked.len(),
        matching_statements: outcomes.iter().filter(|outcome| outcome.matches()).count(),
        unmet_obligations,
        codes: codes.into_iter().collect(),
    }
}

/// The counts of `forms`.
pub(crate) fn tally<'a>(forms: impl Iterator<Item = &'a FormResult>) -> FormTally {
    let mut tally = FormTally::default();
    for form in forms {
        tally.catalogued += 1;
        let count = match form.state {
            ResultState::NotTranslatable => &mut tally.not_translatable,
            ResultState::Matching => &mut tally.matching,
            ResultState::MatchingWithinUlps => &mut tally.matching_within_ulps,
            ResultState::MatchingWithinEstimate => &mut tally.matching_within_estimate,
            ResultState::MatchingWithDeclaredRefusals => &mut tally.matching_with_declared_refusals,
            ResultState::SyntaxOnly => &mut tally.syntax_only,
            ResultState::Refused => &mut tally.refused,
            ResultState::UnmetObligations => &mut tally.unmet_obligations,
            ResultState::NoObligations => &mut tally.no_obligations,
            ResultState::Differs => &mut tally.differs,
            ResultState::Unmeasured => &mut tally.unmeasured,
        };
        *count += 1;
    }
    tally.translatable = tally.catalogued - tally.not_translatable;
    tally
}

/// The whole catalogue's tally and one per family.
pub(crate) fn family_tallies(forms: &[FormResult]) -> (FormTally, BTreeMap<String, FormTally>) {
    let families: BTreeSet<&str> = forms.iter().map(|form| form.family.as_str()).collect();
    let mut by_family: BTreeMap<String, FormTally> = BTreeMap::new();
    for family in families {
        let members = forms.iter().filter(|form| form.family == family);
        by_family.insert(family.to_owned(), tally(members));
    }
    (tally(forms.iter()), by_family)
}

/// The statement counts; `linked` says which statements link to at least one form.
pub(crate) fn statement_tally(
    statements: &[RecordedStatement],
    linked: &BTreeSet<&str>,
) -> StatementTally {
    let mut tally = StatementTally::default();
    for statement in statements {
        let outcome = statement.outcome;
        *tally.by_outcome.entry(outcome).or_default() += 1;
        if !outcome.recorded() {
            continue;
        }
        tally.recorded += 1;
        tally.matching += usize::from(outcome.matches());
        tally.matching_rows += usize::from(outcome == StatementOutcome::Matching);
        tally.matching_within_ulps += usize::from(outcome == StatementOutcome::MatchingWithinUlps);
        tally.matching_within_estimate +=
            usize::from(outcome == StatementOutcome::MatchingWithinEstimate);
        tally.matching_errors += usize::from(matches!(
            outcome,
            StatementOutcome::MatchingError | StatementOutcome::MatchingRejection
        ));
        tally.unlinked += usize::from(!linked.contains(statement.reference.as_str()));
        tally.refused_in_setup += usize::from(
            outcome.refused()
                && statement
                    .refused_statement
                    .as_ref()
                    .is_some_and(|stopped| stopped.setup),
        );
    }
    tally
}

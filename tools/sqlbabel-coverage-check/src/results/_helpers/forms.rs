//! Each form's state from its linked statements, and the tallies by family.

use std::collections::{BTreeMap, BTreeSet};

use crate::results::constants::OBLIGATION_CASES_PREFIX;
use crate::results::models::{
    Classification, FormResult, FormTally, ObligationKind, RecordedStatement, ResultState,
    ResultsFiles, StatementOutcome, StatementTally,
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
    let opted_in = outcomes.contains(&StatementOutcome::MatchingWithOptIn);
    let within_ulps = outcomes.contains(&StatementOutcome::MatchingWithinUlps);
    let within_estimate = outcomes.contains(&StatementOutcome::MatchingWithinEstimate);
    match (
        exact || within_ulps || within_estimate || opted_in,
        obligations_met,
    ) {
        (true, Some(true)) if opted_in => ResultState::MatchingWithOptIn,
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
    let counted = if counted.is_empty() && outcomes.iter().all(|o| *o == StatementOutcome::Refused)
    {
        &outcomes
    } else {
        &counted
    };
    let codes: BTreeSet<String> = linked
        .iter()
        .filter(|statement| statement.outcome.refused())
        .flat_map(|statement| statement.codes.iter().cloned())
        .collect();
    FormResult {
        id: id.to_owned(),
        family: family.to_owned(),
        classification: None,
        state: form_state(
            listed,
            (counted, refusing || counted.len() < outcomes.len()),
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
            ResultState::MatchingWithOptIn => &mut tally.matching_with_opt_in,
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
        tally.matching_with_opt_in += usize::from(outcome == StatementOutcome::MatchingWithOptIn);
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

/// Only statements set aside by the signed-group checks can leave a linked form unmeasured.
pub(crate) fn classify(
    files: &ResultsFiles,
    statements: &[RecordedStatement],
    results: &mut [FormResult],
) -> Vec<String> {
    let Some(limits) = &files.review.limits else {
        return Vec::new();
    };
    let mut reasons: BTreeMap<&String, (String, String)> = BTreeMap::new();
    let mut problems: Vec<String> = Vec::new();
    let pending: BTreeSet<&str> = statements
        .iter()
        .filter(|statement| {
            statement.outcome == StatementOutcome::UnrecordedTranslates
                && statement.effect.is_none()
        })
        .map(|statement| statement.reference.as_str())
        .collect();
    for item in &files.obligations {
        if item.kind == ObligationKind::Effect
            && let [case] = item.cases.as_slice()
            && let Some(reference) = case.strip_prefix(OBLIGATION_CASES_PREFIX)
            && pending.contains(reference)
        {
            reasons.insert(
                &item.id,
                (
                    reference.to_owned(),
                    "awaiting the effect receipt".to_owned(),
                ),
            );
        }
    }
    for (id, limit) in limits {
        if limit.control.is_some() || limit.syntax_case.is_some() {
            let source_form = id.rsplit_once('.').map(|(form, _)| form);
            let Some(form) = results.iter_mut().find(|form| {
                Some(form.id.as_str()) == source_form
                    && form.state == ResultState::Unmeasured
                    && form.statements == 0
                    && form.unmet_obligations.is_empty()
                    && form.classification.is_none()
            }) else {
                problems.push(format!("{id}: stale source control"));
                continue;
            };
            let key = format!("{id}: {}", limit.hash);
            let reason = match &limit.control {
                Some(control) => format!(
                    "{} {}: {} {}",
                    control.code, control.construct, limit.reason, control.documentation
                ),
                None => limit.reason.clone(),
            };
            form.classification = Some(Classification::DocumentedLimit {
                evidence: BTreeMap::from([(key, reason)]),
            });
            continue;
        }
        let current = results.iter().any(|form| {
            matches!(
                form.state,
                ResultState::Unmeasured | ResultState::UnmetObligations
            ) && form.unmet_obligations.contains(id)
        });
        let Some(item) = files
            .obligations
            .iter()
            .find(|item| current && item.id == *id)
        else {
            problems.push(format!("{id}: limit needs a current unmet obligation"));
            continue;
        };
        let receipt = statements.iter().find(|statement| {
            statement.outcome == StatementOutcome::Refused
                && statement.hash == limit.hash
                && item
                    .cases
                    .contains(&format!("{OBLIGATION_CASES_PREFIX}{}", statement.reference))
        });
        if let Some(statement) = receipt.filter(|_| !limit.reason.trim().is_empty()) {
            reasons.insert(id, (statement.reference.clone(), limit.reason.clone()));
        } else {
            problems.push(format!(
                "{id}: limit needs its cited refused recording and reason"
            ));
        }
    }
    for form in results {
        if !matches!(
            form.state,
            ResultState::Unmeasured | ResultState::UnmetObligations
        ) {
            continue;
        }
        let mut evidence: BTreeMap<String, String> = BTreeMap::new();
        if let Some(Classification::DocumentedLimit { evidence: signed }) =
            form.classification.take()
        {
            evidence = signed;
        }
        let complete = form.unmet_obligations.iter().all(|id| {
            let Some((reference, reason)) = reasons.get(id) else {
                return false;
            };
            evidence.insert(format!("{id}: {reference}"), reason.clone());
            true
        });
        form.classification = Some(if complete && !evidence.is_empty() {
            Classification::DocumentedLimit { evidence }
        } else {
            Classification::Unclassified
        });
    }
    problems
}

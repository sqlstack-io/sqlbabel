//! Cases the links file leaves uncredited: each must be recorded and diverge as its reason expects, and its obligation must have a credited stand-in.

use std::collections::{BTreeMap, BTreeSet};

use crate::results::constants::{
    DIVERGENCE_CODE_PREFIX, OBLIGATION_CASES_PREFIX, ROW_ORDER_DIVERGENCES, TRANSLATION_CASES,
};
use crate::results::models::{
    LinksFile, RecordedStatement, StatementOutcome, TranslationObligation, UncreditedReason,
};

/// Each uncredited case's statement reference and its reason.
pub(crate) fn uncredited_cases(links: &LinksFile) -> BTreeMap<&str, UncreditedReason> {
    let mut cases: BTreeMap<&str, UncreditedReason> = BTreeMap::new();
    for group in &links.uncredited {
        for case in &group.cases {
            cases.insert(case, group.reason);
        }
    }
    cases
}

/// Whether a count is zero, so a report without uncredited obligations does not name them.
pub(crate) fn is_none(count: &usize) -> bool {
    *count == 0
}

/// The divergences whose raise shows a case's result depends on what `reason` names.
fn divergences(reason: UncreditedReason) -> &'static [&'static str] {
    match reason {
        UncreditedReason::UnspecifiedRowOrder => &ROW_ORDER_DIVERGENCES,
    }
}

/// An obligation's cited cases as statement references.
fn references(obligation: &TranslationObligation) -> impl Iterator<Item = &str> {
    obligation
        .cases
        .iter()
        .map(|case| case.strip_prefix(OBLIGATION_CASES_PREFIX).unwrap_or(case))
}

/// Whether `obligation` cites the statement `case`.
fn cites(obligation: &TranslationObligation, case: &str) -> bool {
    references(obligation).any(|cited| cited == case)
}

/// Every problem with the uncredited cases that the files alone show: a malformed or repeated case, one no required obligation cites, or one whose obligation no obligation of the same form and kind with only credited cases stands in for.
pub(crate) fn cover_problems(
    links: &LinksFile,
    obligations: &[TranslationObligation],
) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for group in &links.uncredited {
        if group.cases.is_empty() {
            problems.push("uncredited: needs cases".to_owned());
        }
        for case in &group.cases {
            if !case.starts_with(TRANSLATION_CASES) || !case.contains(".toml#") {
                problems.push(format!(
                    "uncredited: {case} is not {TRANSLATION_CASES}<family>/<file>.toml#<id>"
                ));
            }
            if !seen.insert(case) {
                problems.push(format!("uncredited: {case} listed twice"));
            }
        }
    }
    let required: Vec<&TranslationObligation> = obligations
        .iter()
        .filter(|obligation| obligation.required)
        .collect();
    let credited = |obligation: &TranslationObligation| {
        !obligation.cases.is_empty() && references(obligation).all(|case| !seen.contains(case))
    };
    for case in &seen {
        let citing: Vec<&&TranslationObligation> = required
            .iter()
            .filter(|obligation| cites(obligation, case))
            .collect();
        if citing.is_empty() {
            problems.push(format!(
                "uncredited: {case} is cited by no required obligation"
            ));
        }
        for obligation in citing {
            let stand_in = required.iter().any(|other| {
                credited(other)
                    && other.form == obligation.form
                    && other.kind == obligation.kind
                    && other.subkind == obligation.subkind
            });
            if !stand_in {
                problems.push(format!(
                    "uncredited: {case} leaves obligation {} with no {:?} obligation of {} \
                     citing only credited cases",
                    obligation.id, obligation.kind, obligation.form
                ));
            }
        }
    }
    problems
}

/// Every uncredited case that no statement records, or whose statement does not raise a divergence its reason names.
pub(crate) fn record_problems(links: &LinksFile, statements: &[RecordedStatement]) -> Vec<String> {
    let recorded: BTreeMap<&str, &RecordedStatement> = statements
        .iter()
        .map(|statement| (statement.reference.as_str(), statement))
        .collect();
    let mut problems: Vec<String> = Vec::new();
    for (case, reason) in uncredited_cases(links) {
        let Some(statement) = recorded
            .get(case)
            .filter(|statement| statement.outcome.recorded())
        else {
            problems.push(format!(
                "uncredited: no recorded statement is the case {case}"
            ));
            continue;
        };
        let codes: Vec<String> = divergences(reason)
            .iter()
            .map(|divergence| format!("{DIVERGENCE_CODE_PREFIX}{divergence}"))
            .collect();
        let diverges = statement.outcome == StatementOutcome::DeclaredDivergence
            && statement.codes.iter().any(|code| codes.contains(code));
        if !diverges {
            problems.push(format!(
                "uncredited: {case} is {:?}, not a declared divergence of {}",
                statement.outcome,
                divergences(reason).join(" or ")
            ));
        }
    }
    problems
}

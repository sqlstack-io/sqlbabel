//! `[[no_overload]]` groups: one recorded no-matching-function error reaching every form of its function name.

use std::collections::{BTreeMap, BTreeSet};

use crate::results::_helpers::links::FunctionIndex;
use crate::results::constants::{FUNCTION_PREFIX, NO_OVERLOAD_SQLSTATE, OBLIGATION_CASES_PREFIX};
use crate::results::models::{
    LinksFile, NoOverload, ObligationKind, RecordedStatement, TranslationObligation,
};

/// Every problem with the `[[no_overload]]` groups: a reason missing, a function listed twice, an SQLSTATE other than the no-matching-function error, forms other than every form of the function name, or no recorded statement calling the function with that error.
pub(crate) fn no_overload_problems(
    links: &LinksFile,
    statements: &[RecordedStatement],
    functions: &FunctionIndex,
) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for group in &links.no_overloads {
        let name = group.function.as_str();
        if group.reason.trim().is_empty() {
            problems.push(format!("no_overload {name}: needs a reason"));
        }
        if !seen.insert(name) {
            problems.push(format!("no_overload {name}: listed twice"));
        }
        if group.sqlstate != NO_OVERLOAD_SQLSTATE {
            problems.push(format!(
                "no_overload {name}: SQLSTATE {} is not the no-matching-function error {NO_OVERLOAD_SQLSTATE}",
                group.sqlstate
            ));
        }
        let every: BTreeSet<&str> = functions
            .forms
            .get(name)
            .into_iter()
            .flatten()
            .map(|(id, _)| id.as_str())
            .collect();
        let listed: BTreeSet<&str> = group.forms.iter().map(String::as_str).collect();
        if every.is_empty() {
            problems.push(format!(
                "no_overload {name}: no catalogued form has this function name"
            ));
        } else if listed != every || listed.len() != group.forms.len() {
            problems.push(format!(
                "no_overload {name}: must list every form of the function name once: {}",
                every.into_iter().collect::<Vec<_>>().join(", ")
            ));
        }
        if !statements.iter().any(|statement| raises(statement, group)) {
            problems.push(format!(
                "no_overload {name}: no recorded statement calls it and records {NO_OVERLOAD_SQLSTATE}"
            ));
        }
    }
    problems
}

/// The `[[no_overload]]` group through which a statement of `reference` reaches `obligation`'s form, if any: only an error-parity obligation, since a call no overload fits says nothing about the values another argument type returns.
pub(crate) fn reaching_group<'a>(
    links: &'a LinksFile,
    by_case: &BTreeMap<&str, Vec<&RecordedStatement>>,
    (obligation, reference): (&TranslationObligation, &str),
) -> Option<&'a NoOverload> {
    if obligation.kind != ObligationKind::ErrorParity {
        return None;
    }
    let group = links
        .no_overloads
        .iter()
        .find(|group| group.forms.contains(&obligation.form))?;
    by_case
        .get(reference)?
        .iter()
        .any(|statement| raises(statement, group))
        .then_some(group)
}

/// The citations a `[[no_overload]]` group reaches, by function name, each as `<obligation> <case>`.
pub(crate) fn no_overload_citations(
    obligations: &[TranslationObligation],
    statements: &[RecordedStatement],
    links: &LinksFile,
) -> BTreeMap<String, Vec<String>> {
    let by_case = statements_by_case(statements);
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for obligation in obligations {
        for case in &obligation.cases {
            let reference = case.strip_prefix(OBLIGATION_CASES_PREFIX).unwrap_or(case);
            if let Some(group) = reaching_group(links, &by_case, (obligation, reference)) {
                found
                    .entry(group.function.clone())
                    .or_default()
                    .push(format!("{} {case}", obligation.id));
            }
        }
    }
    found
}

/// Each case's recorded statements.
pub(crate) fn statements_by_case(
    statements: &[RecordedStatement],
) -> BTreeMap<&str, Vec<&RecordedStatement>> {
    let mut by_case: BTreeMap<&str, Vec<&RecordedStatement>> = BTreeMap::new();
    for statement in statements {
        by_case
            .entry(statement.reference.as_str())
            .or_default()
            .push(statement);
    }
    by_case
}

/// Whether `statement` calls `group`'s function and recorded its SQLSTATE; a statement verify recorded no SQLSTATE for reaches nothing.
fn raises(statement: &RecordedStatement, group: &NoOverload) -> bool {
    statement.error_sqlstate.as_deref() == Some(group.sqlstate.as_str())
        && statement
            .constructs
            .iter()
            .any(|key| key.strip_prefix(FUNCTION_PREFIX) == Some(group.function.as_str()))
}

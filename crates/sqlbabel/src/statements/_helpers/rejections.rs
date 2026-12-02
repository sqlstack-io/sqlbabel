//! Keeps a matching rejection only where SQLBabel's refusal is specific to the invalid use, and names the valid cases that keep one refused.

use std::collections::{BTreeMap, BTreeSet};

use sqlbabel_diagnostics::diagnostics::constants::MISSING_RULE;
use sqlbabel_evidence::cases::models::LoadedCase;

use crate::statements::models::{Outcome, Statement};

/// The references of the cases that declare `compile_error`.
pub(crate) fn declared_compile_errors<'a>(
    cases: &BTreeMap<&'a str, &LoadedCase>,
) -> BTreeSet<&'a str> {
    cases
        .iter()
        .filter(|(_, case)| case.compile_error)
        .map(|(reference, _)| *reference)
        .collect()
}

/// `statements` with each unspecific matching rejection turned back into a refusal; one kept refused only because valid cases of its file are refused on one of its keys names those cases.
pub(crate) fn keep_specific_rejections(
    mut statements: Vec<Statement>,
    declared: &BTreeSet<&str>,
) -> Vec<Statement> {
    let refused_valid = refused_valid_cases(&statements, declared);
    for statement in &mut statements {
        if statement.outcome != Outcome::MatchingRejection {
            continue;
        }
        let siblings = siblings(statement, &refused_valid);
        let missing_rule = statement.codes.iter().any(|code| code == MISSING_RULE);
        if missing_rule || !siblings.is_empty() {
            statement.outcome = Outcome::Refused;
        }
        if !missing_rule {
            statement.rejection_siblings = siblings.into_iter().map(str::to_owned).collect();
        }
    }
    statements
}

/// The references of each case file's refused cases that are not in `declared`, by each construct key they are refused on.
fn refused_valid_cases(
    statements: &[Statement],
    declared: &BTreeSet<&str>,
) -> BTreeMap<String, BTreeMap<String, BTreeSet<String>>> {
    let mut cases: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
    for statement in statements {
        if statement.outcome == Outcome::Refused && !declared.contains(statement.reference.as_str())
        {
            let file = cases
                .entry(case_file(&statement.reference).to_owned())
                .or_default();
            for key in &statement.refused {
                file.entry(key.clone())
                    .or_default()
                    .insert(statement.reference.clone());
            }
        }
    }
    cases
}

/// The valid cases of `statement`'s file refused on one of its keys.
fn siblings<'a>(
    statement: &Statement,
    refused_valid: &'a BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
) -> BTreeSet<&'a str> {
    let Some(file) = refused_valid.get(case_file(&statement.reference)) else {
        return BTreeSet::new();
    };
    statement
        .refused
        .iter()
        .filter_map(|key| file.get(key))
        .flatten()
        .map(String::as_str)
        .collect()
}

/// The case file of a `<file>#<id>` reference.
fn case_file(reference: &str) -> &str {
    reference
        .split_once('#')
        .map_or(reference, |(file, _)| file)
}

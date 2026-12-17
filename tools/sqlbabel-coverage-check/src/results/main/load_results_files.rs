//! `load_results_files`: the link, list and review files, checked against the catalogue.

use std::collections::BTreeMap;
use std::path::Path;

use crate::formats::models::{Expect, ObligationKind, SyntaxCoverage};
use crate::results::_helpers::files::{load_control, load_files};
use crate::results::models::ResultsFiles;
use crate::translation::main::catalogued_forms::catalogued_forms;

/// The files under the translation `directory`, with the cited cases under `cases`, or every problem.
pub fn load_results_files(
    (directory, cases): (&Path, &Path),
    coverage: &SyntaxCoverage,
) -> Result<ResultsFiles, Vec<String>> {
    let mut files = load_files((directory, cases), &catalogued_forms(coverage, None))?;
    let sources: BTreeMap<&str, &str> = coverage
        .catalogue
        .values()
        .flatten()
        .map(|form| (form.id.as_str(), form.source.as_str()))
        .collect();
    let mut problems: Vec<String> = files
        .raising
        .iter()
        .filter(|form| sources.get(form.id.as_str()) != Some(&form.source.as_str()))
        .map(|form| {
            format!(
                "raising forms: {} cites {}, not its catalogue source",
                form.id, form.source
            )
        })
        .collect();
    problems.extend(load_limits(cases, coverage, &mut files));
    match problems.is_empty() {
        true => Ok(files),
        false => Err(problems),
    }
}

fn load_limits(cases: &Path, coverage: &SyntaxCoverage, files: &mut ResultsFiles) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    if cases.with_file_name("receipts").join("limits").is_dir() {
        files.review.limits.get_or_insert_with(BTreeMap::new);
    }
    if let Some(limits) = &mut files.review.limits {
        let mut reasons: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        for (id, limit) in limits {
            if limit.reason.trim().is_empty() || !reasons.insert(limit.reason.trim()) {
                problems.push(format!("{id}: expected a specific, distinct reason"));
            }
            if let Some(case_id) = &limit.syntax_case {
                let positive = coverage
                    .obligations
                    .values()
                    .flatten()
                    .any(|o| o.id == *id && o.required && o.kind == ObligationKind::Positive);
                let bound = coverage.cases.values().flatten().any(|case| {
                    case.case_id == *case_id
                        && case.sql_sha256 == limit.hash
                        && case.obligations.contains(id)
                        && match case.expect {
                            Some(Expect::Accept) => positive,
                            Some(Expect::Observe) => true,
                            _ => false,
                        }
                });
                if !bound {
                    problems.push(format!("{id}: invalid syntax control {case_id}"));
                }
            } else if coverage
                .obligations
                .values()
                .flatten()
                .any(|o| o.required && o.kind == ObligationKind::Positive && o.id == *id)
            {
                match load_control(cases, id, &limit.hash) {
                    Ok(control) => limit.control = Some(control),
                    Err(problem) => problems.push(problem),
                }
            } else if !files.obligations.iter().any(|o| o.required && o.id == *id) {
                problems.push(format!("{id}: unknown limit obligation"));
            }
        }
    }
    problems
}

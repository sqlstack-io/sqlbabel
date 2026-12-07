//! `load_results_files`: the link, list and review files, checked against the catalogue.

use std::collections::BTreeMap;
use std::path::Path;

use crate::formats::models::SyntaxCoverage;
use crate::results::_helpers::files::load_files;
use crate::results::models::ResultsFiles;
use crate::translation::main::catalogued_forms::catalogued_forms;

/// The files under the translation `directory`, with the cited cases under `cases`, or every problem.
pub fn load_results_files(
    (directory, cases): (&Path, &Path),
    coverage: &SyntaxCoverage,
) -> Result<ResultsFiles, Vec<String>> {
    let files = load_files((directory, cases), &catalogued_forms(coverage, None))?;
    let sources: BTreeMap<&str, &str> = coverage
        .catalogue
        .values()
        .flatten()
        .map(|form| (form.id.as_str(), form.source.as_str()))
        .collect();
    let problems: Vec<String> = files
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
    match problems.is_empty() {
        true => Ok(files),
        false => Err(problems),
    }
}

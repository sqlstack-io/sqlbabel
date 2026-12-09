//! `load_cases`: every case under the cases directory, validated against the policy.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use sqlbabel_policy::policy::models::Policy;

use crate::cases::_helpers::files::read_case_files;
use crate::cases::_helpers::loading::{load_file, with_listed_divergences};
use crate::cases::models::{CaseFile, LoadedCase};
use crate::constants::{CASE_FILE_EXTENSION, HAND_FILE_SUFFIX};
use crate::errors::EvidenceError;

/// Loads and validates every `.toml` case file under `directory`, sorted by reference, each case the policy lists under `expected_divergences` expecting its divergence; [`missing_listed`](crate::cases::main::missing_listed::missing_listed) checks the list against the whole cases root. A file's required inputs may be covered by the cases of its `.hand.toml` sibling of the same category; a hand file's own are covered only by its own cases.
pub fn load_cases(directory: &Path, policy: &Policy) -> Result<Vec<LoadedCase>, EvidenceError> {
    let mut cases: Vec<LoadedCase> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    let files = read_case_files(directory)?;
    let hand = hand_siblings(&files);
    for (relative, file) in files {
        let (file, declared) = with_listed_divergences(&relative, file, policy);
        problems.extend(declared);
        let sibling = hand
            .get(relative.as_str())
            .filter(|(category, _)| *category == file.category)
            .map(|(_, tags)| tags.clone())
            .unwrap_or_default();
        match load_file(&relative, &file, policy, &sibling) {
            Ok(loaded) => cases.extend(loaded),
            Err(found) => problems.extend(found),
        }
    }
    if !problems.is_empty() {
        return Err(EvidenceError::InvalidCases(problems));
    }
    cases.sort_by(|left, right| left.reference.cmp(&right.reference));
    Ok(cases)
}

/// For each `<form>.hand.toml`, the generated `<form>.toml` it stands beside, with the hand file's category and every tag its cases carry.
fn hand_siblings(files: &[(String, CaseFile)]) -> BTreeMap<String, (String, BTreeSet<String>)> {
    files
        .iter()
        .filter_map(|(relative, file)| {
            let form = relative.strip_suffix(HAND_FILE_SUFFIX)?;
            Some((
                format!("{form}.{CASE_FILE_EXTENSION}"),
                (file.category.clone(), case_tags(file)),
            ))
        })
        .collect()
}

/// Every tag the cases of `file` carry.
fn case_tags(file: &CaseFile) -> BTreeSet<String> {
    let mut tags: BTreeSet<String> = BTreeSet::new();
    for case in &file.cases {
        tags.extend(case.tags.iter().cloned());
    }
    tags
}

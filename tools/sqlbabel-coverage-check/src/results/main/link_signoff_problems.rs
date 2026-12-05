//! `link_signoff_problems`: whether the link indexes are signed off at their current SHA-256s, or listed as unsigned for now.

use crate::formats::models::SyntaxCoverage;
use crate::results::_helpers::files;
use crate::results::_helpers::links::function_index;
use crate::results::models::ResultsFiles;

/// A problem for each link index (`form-links`, `function-links`) a reviewer has not signed off at its current SHA-256 and `unsigned-signoffs.toml` does not list, and for each listed one that is signed off at it.
pub fn link_signoff_problems(coverage: &SyntaxCoverage, files: &ResultsFiles) -> Vec<String> {
    let functions = function_index(coverage, &files.argument_types);
    files::link_signoff_problems(files, &functions.sha256)
}

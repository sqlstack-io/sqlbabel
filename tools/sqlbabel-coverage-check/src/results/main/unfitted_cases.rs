//! `unfitted_cases`: the cases whose parsed calls fit none of their own form's argument counts.

use std::collections::BTreeSet;

use crate::formats::models::SyntaxCoverage;
use crate::results::_helpers::links::function_index;
use crate::results::_helpers::obligations::misfit_cases;
use crate::results::models::{ResultsFiles, StatementsFile};

/// Each case of `statements` reaching the form its file names by no link, whose parsed calls of a name linking that form fit none of its argument counts, as `<form> <case>`.
pub fn unfitted_cases(
    coverage: &SyntaxCoverage,
    files: &ResultsFiles,
    statements: &StatementsFile,
) -> BTreeSet<String> {
    let functions = function_index(coverage, &files.argument_types);
    misfit_cases(
        &statements.statements,
        (&functions, &files.links),
        &files.case_forms,
    )
}

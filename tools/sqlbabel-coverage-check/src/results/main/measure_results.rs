//! `measure_results`: every catalogue form's state from the recorded statements linked to it.

use std::collections::BTreeSet;

use crate::formats::models::SyntaxCoverage;
use crate::results::_helpers::links::{charged_forms, function_index};
use crate::results::_helpers::obligations::{
    cited_form_citations, obligation_states, unreached_citations,
};
use crate::results::_helpers::report::{
    accepted_statements, assemble, convert_refused_statements, credit_rejections, form_results,
    link_all,
};
use crate::results::_helpers::uncredited::record_problems;
use crate::results::constants::{STATEMENTS_FORMAT, UNREACHED_CITATIONS_FILE};
use crate::results::models::{ResultsFiles, ResultsReport, StatementsFile};

/// The report, or every problem: a wrong format, an uncredited case not diverging as listed, unmapped constructs, or a listed form matching.
pub fn measure_results(
    coverage: &SyntaxCoverage,
    files: &ResultsFiles,
    statements: &StatementsFile,
) -> Result<ResultsReport, Vec<String>> {
    if statements.format != STATEMENTS_FORMAT {
        return Err(vec![format!(
            "statements format {} is not {STATEMENTS_FORMAT}",
            statements.format
        )]);
    }
    let statements = statements.statements.as_slice();
    let uncredited = record_problems(&files.links, statements);
    if !uncredited.is_empty() {
        return Err(uncredited);
    }
    let refused = convert_refused_statements(files, statements)?;
    let (statements, credited) = credit_rejections(statements, &refused);
    let statements = statements.as_slice();
    let functions = function_index(coverage, &files.argument_types);
    let charged = charged_forms(statements, &functions, (&files.links, &files.tolerance))?;
    let links = link_all(statements, (&functions, &charged), files)?;
    let unreached = unreached_citations(&files.obligations, statements, (&functions, &files.links));
    let found: BTreeSet<&String> = unreached.iter().collect();
    let problems: Vec<String> = unreached
        .iter()
        .filter(|citation| !files.unreached.contains(*citation))
        .map(|citation| {
            format!("citation {citation}: no statement of the case reaches its obligation's form; fix the case or list it in {UNREACHED_CITATIONS_FILE}")
        })
        .chain(
            files
                .unreached
                .iter()
                .filter(|citation| !found.contains(citation))
                .map(|citation| {
                    format!("citation {citation} now reaches its obligation's form; remove it from {UNREACHED_CITATIONS_FILE}")
                }),
        )
        .collect();
    if !problems.is_empty() {
        return Err(problems);
    }
    let states = obligation_states(
        &files.obligations,
        statements,
        (&files.links, &charged, &refused),
        &files.unreached,
    )?;
    let accepted = accepted_statements(files, statements)?;
    let set_aside: BTreeSet<&str> = accepted.union(&refused).copied().collect();
    let results = form_results(coverage, files, (statements, &links, &set_aside), &states)?;
    let mut report = assemble(
        files,
        functions,
        (statements, &links),
        (results, states, accepted),
    );
    report.declared_convert_refusals = refused.into_iter().map(str::to_owned).collect();
    report.credited_rejections = credited;
    (report.cited_form_citations, report.setup_key_citations) =
        cited_form_citations(&files.obligations, statements, &files.links);
    report.unreached_citations = unreached;
    Ok(report)
}

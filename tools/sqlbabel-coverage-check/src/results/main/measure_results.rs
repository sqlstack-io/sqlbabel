//! `measure_results`: every catalogue form's state from the recorded statements linked to it.

use std::collections::BTreeSet;

use crate::formats::models::SyntaxCoverage;
use crate::results::_helpers::links::{checked_function_index, tolerance_forms};
use crate::results::_helpers::obligations::{cited_cases, obligation_states};
use crate::results::_helpers::report::{
    accepted_statements, assemble, convert_refused_statements, credit_rejections, form_results,
    link_all,
};
use crate::results::_helpers::uncredited::record_problems;
use crate::results::constants::STATEMENTS_FORMAT;
use crate::results::models::{ResultsFiles, ResultsReport, StatementsFile};

/// The report, or every problem: a wrong format, an uncredited case not diverging as listed, a statement over columns of two types `[[within]]` entries give a function's forms or narrowed by one with no call of that type, unmapped constructs, or a listed form matching.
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
    let functions =
        checked_function_index((coverage, &files.argument_types), statements, &files.links)?;
    let (charged, estimated) = tolerance_forms(statements, &functions, files)?;
    let links = link_all(statements, (&functions, &charged), files)?;
    let [unreached, cited_forms, setup_keys] = cited_cases(files, statements, &functions)?;
    let accepted = accepted_statements(files, statements)?;
    let set_aside: BTreeSet<&str> = accepted.union(&refused).copied().collect();
    let (states, declared_cases) = obligation_states(files, statements, (&charged, &set_aside))?;
    let results = form_results(
        coverage,
        files,
        (statements, &links, &set_aside),
        (&states, &estimated),
    )?;
    let mut report = assemble(
        files,
        functions,
        (statements, &links),
        (results, states, accepted),
    );
    report.declared_convert_refusals = refused.into_iter().map(str::to_owned).collect();
    report.declared_obligation_cases = declared_cases;
    report.credited_rejections = credited;
    report.cited_form_citations = cited_forms;
    report.setup_key_citations = setup_keys;
    report.unreached_citations = unreached;
    Ok(report)
}

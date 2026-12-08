//! `write_translation_statements`: every case's outcome and constructs, as a JSON file.

use std::collections::BTreeMap;
use std::path::Path;

use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::results::models::ResultMetadata;
use sqlbabel_evidence::verify::models::VerifyReport;
use sqlbabel_evidence::verify::types::CaseConverter;

use crate::statements::_helpers::outcomes::case_statement;
use crate::statements::_helpers::rejections::{declared_compile_errors, keep_specific_rejections};
use crate::statements::constants::STATEMENTS_FORMAT;
use crate::statements::models::{Statement, StatementsFile};

/// Writes every case's statement to `path`, with the SQLSTATE and any environment fault of each error recorded in `results`, and how many, or why it could not.
pub fn write_translation_statements(
    path: &Path,
    (cases, results): (&[LoadedCase], &Path),
    report: &VerifyReport,
    converter: &dyn CaseConverter,
) -> Result<usize, String> {
    let cases: BTreeMap<&str, &LoadedCase> = cases
        .iter()
        .map(|case| (case.reference.as_str(), case))
        .collect();
    let mut statements: Vec<Statement> = Vec::new();
    for verdict in &report.cases {
        let Some(case) = cases.get(verdict.reference.as_str()) else {
            return Err(format!("{}: no such case", verdict.reference));
        };
        let error = recorded_error(results, &verdict.hash)?;
        statements.push(case_statement(case, verdict, converter, error)?);
    }
    let statements = keep_specific_rejections(statements, &declared_compile_errors(&cases));
    let count = statements.len();
    let file = StatementsFile {
        format: STATEMENTS_FORMAT,
        statements,
    };
    let text = serde_json::to_string_pretty(&file).map_err(|error| error.to_string())? + "\n";
    std::fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(count)
}

/// The SQLSTATE of the error stored for case `hash` in `results`, and why it answers the environment rather than the case, each `None` when no result, no error or no such reason is stored.
fn recorded_error(results: &Path, hash: &str) -> Result<(Option<String>, Option<String>), String> {
    let path = results.join(format!("{hash}.json"));
    if !path.exists() {
        return Ok((None, None));
    }
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let metadata: ResultMetadata =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(metadata
        .error
        .map_or((None, None), |error| (error.sqlstate, error.environment)))
}

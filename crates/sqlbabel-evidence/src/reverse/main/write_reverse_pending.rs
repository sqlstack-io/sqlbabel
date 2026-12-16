//! `write_reverse_pending`: a target pending file for every DuckDB case whose conversion is unrecorded.

use std::collections::BTreeSet;
use std::path::Path;

use crate::cases::models::{CaseRole, LoadedCase};
use crate::constants::EVIDENCE_FORMAT;
use crate::errors::EvidenceError;
use crate::pending::main::remove_stale::remove_stale;
use crate::pending::models::{PendingCase, PendingSummary};
use crate::reverse::main::reverse_result_key::reverse_result_key;
use crate::reverse::types::ReverseTarget;
use crate::verify::models::Conversion;
use crate::verify::types::CaseConverter;

/// Writes `<key>.json` into `out` for each converted query or effect case with no recording, its source SQL the target conversion, and removes stale pending files; refused cases get none.
pub fn write_reverse_pending(
    cases: &[LoadedCase],
    (target, converter): (&dyn ReverseTarget, &dyn CaseConverter),
    (results, out): (&Path, &Path),
    duckdb_version: &str,
) -> Result<PendingSummary, EvidenceError> {
    std::fs::create_dir_all(out)
        .map_err(|error| EvidenceError::Io(format!("{}: {error}", out.display())))?;
    let mut summary = PendingSummary::default();
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    for case in cases
        .iter()
        .filter(|case| case.role == CaseRole::Conversion)
    {
        let pending = match case.effect {
            Some(_) => target.effect_pending(case, converter, duckdb_version),
            None => query_pending(target, case, converter, duckdb_version),
        };
        let Some(pending) = pending else {
            continue;
        };
        let name = format!("{}.json", pending.case_hash);
        if results.join(&name).exists() {
            summary.recorded += 1;
            continue;
        }
        let text = serde_json::to_string_pretty(&pending)
            .map_err(|error| EvidenceError::Io(error.to_string()))?;
        std::fs::write(out.join(&name), text + "\n")
            .map_err(|error| EvidenceError::Io(format!("{name}: {error}")))?;
        wanted.insert(name);
        summary.written += 1;
    }
    summary.removed = remove_stale(out, &wanted)?;
    Ok(summary)
}

/// The pending file of query case `case`'s conversion, keyed by its reference and the script the target records: its setup statements, if any, then the query; `None` when it does not convert.
fn query_pending(
    target: &dyn ReverseTarget,
    case: &LoadedCase,
    converter: &dyn CaseConverter,
    duckdb_version: &str,
) -> Option<PendingCase> {
    let Conversion::Converted { sql, setup, .. } = converter.convert(case) else {
        return None;
    };
    let sql = target.script(&setup, sql)?;
    Some(PendingCase {
        format: EVIDENCE_FORMAT,
        case_hash: reverse_result_key(target.key_format(), &case.reference, &sql),
        case_reference: case.reference.clone(),
        source_dialect: target.dialect().name().to_owned(),
        session_parameters: case.session_parameters.clone(),
        pinned_parameters: case.pinned_parameters.clone(),
        source_sql: sql,
        duckdb_version: duckdb_version.to_owned(),
        values: None,
        compile_error: None,
        expected_error: case.expected_error.then_some(true),
        setup_sql: Vec::new(),
        setup: Vec::new(),
        effect: None,
        bindings: Vec::new(),
        clock: None,
    })
}

//! `write_reverse_pending`: a BigQuery pending file for every DuckDB case whose conversion is unrecorded.

use std::collections::BTreeSet;
use std::path::Path;

use crate::bigquery::reverse::_helpers::reverse_result_key::reverse_result_key;
use crate::bigquery::reverse::constants::RECORDED_DIALECT;
use crate::cases::models::{CaseRole, LoadedCase};
use crate::constants::EVIDENCE_FORMAT;
use crate::errors::EvidenceError;
use crate::pending::main::write_pending::remove_stale;
use crate::pending::models::{PendingCase, PendingSummary};
use crate::verify::models::Conversion;
use crate::verify::types::CaseConverter;

/// Writes `<key>.json` into `out` for each converted query case with no recording, its source SQL the BigQuery conversion, and removes stale pending files; refused cases get none.
pub fn write_reverse_pending(
    cases: &[LoadedCase],
    converter: &dyn CaseConverter,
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
        let Conversion::Converted { sql, setup, .. } = converter.convert(case) else {
            continue;
        };
        if !setup.is_empty() {
            continue;
        }
        let key = reverse_result_key(&case.reference, &sql);
        if results.join(format!("{key}.json")).exists() {
            summary.recorded += 1;
            continue;
        }
        let pending = PendingCase {
            format: EVIDENCE_FORMAT,
            case_hash: key.clone(),
            case_reference: case.reference.clone(),
            source_dialect: RECORDED_DIALECT.to_owned(),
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
        };
        let name = format!("{key}.json");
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

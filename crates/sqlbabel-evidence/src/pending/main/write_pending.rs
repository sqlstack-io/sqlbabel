//! `write_pending`: a pending file for every case without a recorded result.

use std::collections::BTreeSet;
use std::path::Path;

use crate::cases::models::LoadedCase;
use crate::constants::EVIDENCE_FORMAT;
use crate::errors::EvidenceError;
use crate::pending::_helpers::recorded_statements::{pending_effect, pending_setup};
use crate::pending::main::remove_stale::remove_stale;
use crate::pending::models::{PendingCase, PendingSummary};

/// Writes `<hash>.json` into `out` for each unrecorded case and removes stale pending files.
pub fn write_pending(
    cases: &[LoadedCase],
    results: &Path,
    out: &Path,
    duckdb_version: &str,
) -> Result<PendingSummary, EvidenceError> {
    std::fs::create_dir_all(out)
        .map_err(|error| EvidenceError::Io(format!("{}: {error}", out.display())))?;
    let mut summary = PendingSummary::default();
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    for case in cases {
        if results.join(format!("{}.json", case.hash)).exists() {
            summary.recorded += 1;
            continue;
        }
        let pending = PendingCase {
            format: EVIDENCE_FORMAT,
            case_hash: case.hash.clone(),
            case_reference: case.reference.clone(),
            source_dialect: case.source_dialect.name().to_owned(),
            session_parameters: case.session_parameters.clone(),
            pinned_parameters: case.pinned_parameters.clone(),
            source_sql: case.source_sql.clone(),
            duckdb_version: duckdb_version.to_owned(),
            values: (!case.values).then_some(false),
            compile_error: case.compile_error.then_some(true),
            expected_error: case.expected_error.then_some(true),
            setup_sql: case.setup_sql.clone(),
            setup: pending_setup(case)?,
            effect: pending_effect(case)?,
            bindings: case.bindings.clone(),
            clock: case.clock,
        };
        let name = format!("{}.json", case.hash);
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

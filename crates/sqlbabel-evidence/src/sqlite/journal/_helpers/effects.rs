//! One journal line of a SQLite effect case as its metadata, receipt and probe Arrow files.

use std::path::Path;

use crate::constants::EVIDENCE_FORMAT;
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::pending::models::{PendingCase, PendingEffect};
use crate::results::main::content_sha256::content_sha256;
use crate::results::models::{
    EffectReceipt, ProbeReceipt, ProbeRows, RecordedFailure, RecordedOutcome, ResultMetadata,
    StatementOutcome, StatementResult,
};
use crate::sqlite::journal::_helpers::outcomes::{
    classed_columns, column_types, create_new, metadata, stored_arrow,
};
use crate::sqlite::journal::constants::{FAILED, STEP_PHASE, SUCCEEDED};
use crate::sqlite::journal::models::{
    JournalEffect, JournalProbe, JournalRow, JournalStatement, RowImport,
};
use crate::sqlite::profile::main::sqlite_evidence::sqlite_evidence;

/// An effect result ready to write: its metadata, its receipt, each probe's Arrow files before and after, and the Arrow file of each statement's returned rows by its index.
struct ImportedEffect {
    metadata: ResultMetadata,
    receipt: EffectReceipt,
    probes: Vec<(Vec<u8>, Vec<u8>)>,
    returned: Vec<(usize, Vec<u8>)>,
}

/// Writes effect case `case`'s receipt and probe Arrow files from `row`, then its metadata, so a result is never half written; or says why `row` records none.
pub(crate) fn write_effect(
    (case, effect, row): (&PendingCase, &PendingEffect, &JournalRow),
    (results, engine_version): (&Path, &str),
) -> Result<RowImport, EvidenceError> {
    let imported = match imported_effect((case, effect, row), engine_version) {
        Ok(imported) => imported,
        Err(reason) => return Ok(RowImport::NotRecordable(reason)),
    };
    let hash = &case.case_hash;
    for (index, (before, after)) in imported.probes.iter().enumerate() {
        create_new(
            &results.join(format!("{hash}.p{index}.before.arrow")),
            before,
        )?;
        create_new(&results.join(format!("{hash}.p{index}.after.arrow")), after)?;
    }
    for (index, rows) in &imported.returned {
        create_new(&results.join(format!("{hash}.s{index}.arrow")), rows)?;
    }
    for (name, value) in [
        (format!("{hash}.effect.json"), pretty(&imported.receipt)?),
        (format!("{hash}.json"), pretty(&imported.metadata)?),
    ] {
        create_new(&results.join(name), value.as_bytes())?;
    }
    Ok(RowImport::Effect)
}

/// Effect case `case`'s result from `row`, each probe checked to read back; or why `row` records no case outcome.
fn imported_effect(
    (case, effect, row): (&PendingCase, &PendingEffect, &JournalRow),
    engine_version: &str,
) -> Result<ImportedEffect, String> {
    let journal = match (row.state.as_str(), &row.effect) {
        (SUCCEEDED, Some(journal)) => journal,
        (SUCCEEDED, None) => {
            return Err("the journal records no effect for an effect case".to_owned());
        }
        (state, _) => {
            let reason = row.error.as_ref().map_or_else(String::new, |error| {
                format!(": code {} {}", error.code, error.message)
            });
            return Err(format!("the setup or a probe ended {state}{reason}"));
        }
    };
    if journal.case_hash != case.case_hash {
        return Err(format!(
            "the journal answers pending case {}, not this one, {}",
            journal.case_hash, case.case_hash
        ));
    }
    if let Some(problem) = counts_problem(effect, journal) {
        return Err(problem);
    }
    let base = metadata((case, row), (None, Vec::new()), (None, engine_version));
    let mut outcomes: Vec<StatementOutcome> = Vec::with_capacity(journal.statements.len());
    let mut returned: Vec<(usize, Vec<u8>)> = Vec::new();
    for (index, statement) in journal.statements.iter().enumerate() {
        let mut outcome = statement_outcome(statement)?;
        match (&statement.returned, effect.returning, outcome.outcome) {
            (Some(rows), true, StatementResult::Done) => {
                let (read, file) = probe_rows(rows, &base)?;
                outcome.returned = Some(read);
                returned.push((index, file));
            }
            (None, true, StatementResult::Done) => {
                return Err(format!(
                    "statement {} completed, but the journal records no rows it returned for a case recording them",
                    index + 1
                ));
            }
            (Some(_), _, _) => {
                return Err(format!(
                    "the journal records rows statement {} returned, which the case does not record",
                    index + 1
                ));
            }
            (None, _, _) => {}
        }
        outcomes.push(outcome);
    }
    let mut probes: Vec<ProbeReceipt> = Vec::with_capacity(journal.before.len());
    let mut files: Vec<(Vec<u8>, Vec<u8>)> = Vec::with_capacity(journal.before.len());
    for (before, after) in journal.before.iter().zip(&journal.after) {
        let (before_rows, before_file) = probe_rows(before, &base)?;
        let (after_rows, after_file) = probe_rows(after, &base)?;
        probes.push(ProbeReceipt {
            before: before_rows,
            after: after_rows,
        });
        files.push((before_file, after_file));
    }
    let parts = &effect.parts;
    let receipt = EffectReceipt {
        format: EVIDENCE_FORMAT,
        case_hash: case.case_hash.clone(),
        statements_sha256: parts.statements_sha256.clone(),
        setup_sha256: parts.setup_sha256.clone(),
        state_sha256: parts.state_sha256.clone(),
        parameters_sha256: parts.parameters_sha256.clone(),
        outcomes,
        probes,
        returned_normalisation: None,
    };
    Ok(ImportedEffect {
        metadata: ResultMetadata {
            outcome: RecordedOutcome::Effect,
            columns: Vec::new(),
            row_count: None,
            ..base
        },
        receipt,
        probes: files,
        returned,
    })
}

/// Why the journal does not hold one outcome per statement and two readings per probe of the pending case.
fn counts_problem(effect: &PendingEffect, journal: &JournalEffect) -> Option<String> {
    let wanted = (effect.statements.len(), effect.probes.len());
    let held = (journal.statements.len(), journal.before.len());
    match held == wanted && journal.after.len() == effect.probes.len() {
        true => None,
        false => Some(format!(
            "the journal holds {} statement outcomes and {}/{} probe readings for {} statements and {} probes",
            held.0,
            held.1,
            journal.after.len(),
            wanted.0,
            wanted.1
        )),
    }
}

/// One statement's outcome as the receipt records it; an error SQLite raised while preparing the statement is the case's own fault, never an outcome.
fn statement_outcome(statement: &JournalStatement) -> Result<StatementOutcome, String> {
    match (statement.state.as_str(), &statement.error) {
        (SUCCEEDED, None) => Ok(StatementOutcome {
            outcome: StatementResult::Done,
            affected_rows: statement.affected_rows,
            command: statement.command.clone(),
            error: None,
            returned: None,
            no_result_set: false,
        }),
        (FAILED, Some(error)) if error.phase == STEP_PHASE => Ok(StatementOutcome {
            outcome: StatementResult::Error,
            affected_rows: None,
            command: None,
            error: Some(RecordedFailure {
                environment: None,
                errno: Some(error.code),
                sqlstate: None,
                message: Some(error.message.clone()),
            }),
            returned: None,
            no_result_set: false,
        }),
        (FAILED, Some(error)) => Err(format!(
            "SQLite rejected an effect statement while preparing it (code {}), not a case outcome: {}",
            error.code, error.message
        )),
        (state, _) => Err(format!("an effect statement ended {state}")),
    }
}

/// One probe reading as the receipt names it and its Arrow file, checked to read back as the result `base` describes.
fn probe_rows(probe: &JournalProbe, base: &ResultMetadata) -> Result<(ProbeRows, Vec<u8>), String> {
    let types = column_types((&probe.columns, &probe.rows))?;
    let (arrow, rows) = stored_arrow((&probe.columns, &probe.rows), Some(probe.row_count))?;
    let read = ProbeRows {
        columns: classed_columns(&probe.columns, types),
        row_count: probe.rows.len() as u64,
        arrow_sha256: content_sha256(&arrow),
        bytes_billed: None,
    };
    let probed = ResultMetadata {
        outcome: RecordedOutcome::Rows,
        columns: read.columns.clone(),
        row_count: Some(read.row_count),
        arrow_sha256: Some(read.arrow_sha256.clone()),
        ..base.clone()
    };
    if let Some(Err(error)) = sqlite_evidence().recorded_result(&probed, &rows) {
        return Err(format!("a probe does not read back: {error}"));
    }
    Ok((read, arrow))
}

/// `value` as pretty JSON ending in a line break.
fn pretty<T: serde::Serialize>(value: &T) -> Result<String, EvidenceError> {
    serde_json::to_string_pretty(value)
        .map(|text| text + "\n")
        .map_err(|error| EvidenceError::Io(error.to_string()))
}

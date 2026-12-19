//! One journal line of a Databricks effect case as its metadata, receipt and probe Arrow files.

use std::path::Path;

use crate::constants::{CASE_SCHEMA, EVIDENCE_FORMAT, HOME_CATALOG};
use crate::databricks::journal::_helpers::messages::masked;
use crate::databricks::journal::_helpers::outcomes::{
    create_new, metadata, recorded_failure, text_arrow, warehouse_column,
};
use crate::databricks::journal::constants::{
    CONTROL_SCHEMA_PREFIX, CONTROL_SUFFIX_LENGTH, CREATED_NAME_KINDS, FAILED, RUN_SCHEMA_PREFIX,
    SCHEMA_PREFIXES, SUCCEEDED, UNRECORDED_COLUMNS,
};
use crate::databricks::journal::models::{
    JournalEffect, JournalProbe, JournalRow, JournalStatement, RowImport, RunNames,
};
use crate::databricks::profile::main::databricks_evidence::databricks_evidence;
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::pending::models::{PendingCase, PendingEffect};
use crate::results::main::case_fact_row::case_fact_row;
use crate::results::main::case_name_cell::case_name_cell;
use crate::results::main::content_sha256::content_sha256;
use crate::results::main::holds_facts::holds_facts;
use crate::results::main::is_name_column::is_name_column;
use crate::results::models::{
    EffectReceipt, ProbeReceipt, ProbeRows, RecordedOutcome, ResultMetadata, ReturnedNormalisation,
    StatementOutcome, StatementResult,
};

/// An effect result ready to write: its metadata, its receipt, each probe's Arrow files before and after, and the Arrow file of each statement's returned rows by its index.
struct ImportedEffect {
    metadata: ResultMetadata,
    receipt: EffectReceipt,
    probes: Vec<(Vec<u8>, Vec<u8>)>,
    returned: Vec<(usize, Vec<u8>)>,
}

/// Effect case `case`'s result from `row`, each probe checked to read back; or why `row` records no case outcome.
fn imported_effect(
    (case, effect, row): (&PendingCase, &PendingEffect, &JournalRow),
    warehouse_version: &str,
) -> Result<ImportedEffect, String> {
    let journal = match (row.state.as_str(), &row.effect) {
        (SUCCEEDED, Some(journal)) => journal,
        (SUCCEEDED, None) => {
            return Err("the journal records no effect for an effect case".to_owned());
        }
        (state, _) => {
            let reason = row.error.as_ref().map_or_else(String::new, |error| {
                format!(": {}", error.message.lines().next().unwrap_or_default())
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
    let base = metadata((case, row), None, (None, warehouse_version));
    let names = match (effect.returning, &journal.names) {
        (_, Some(names)) => case_names(names)?,
        (true, None) => {
            return Err(
                "the journal records no names the case ran under, for a case recording the rows its statements return"
                    .to_owned(),
            );
        }
        (false, None) => Vec::new(),
    };
    let names: Vec<(&str, &str)> = names
        .iter()
        .map(|(run, case)| (run.as_str(), case.as_str()))
        .collect();
    let mut outcomes: Vec<StatementOutcome> = Vec::with_capacity(journal.statements.len());
    let mut returned: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut facts = false;
    for (index, statement) in journal.statements.iter().enumerate() {
        let mut outcome = statement_outcome(statement, &names)?;
        match (&statement.returned, effect.returning, outcome.outcome) {
            (Some(rows), true, StatementResult::Done) => {
                let columns: Vec<&str> = rows
                    .columns
                    .iter()
                    .map(|column| column.name.as_str())
                    .collect();
                facts |= holds_facts(&columns);
                let rows = with_case_names(rows, &names)
                    .map_err(|why| format!("statement {}: {why}", index + 1))?;
                let (read, file) = probe_rows(&rows, &base)?;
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
        returned_normalisation: effect.returning.then_some(match facts {
            true => ReturnedNormalisation::CaseFacts,
            false => ReturnedNormalisation::CaseNames,
        }),
    };
    Ok(ImportedEffect {
        metadata: ResultMetadata {
            outcome: RecordedOutcome::Effect,
            columns: Vec::new(),
            row_count: None,
            arrow_sha256: None,
            result_format: None,
            clock: None,
            ..base
        },
        receipt,
        probes: files,
        returned,
    })
}

/// Each name the case ran under, paired with what the receipt writes for it; or why the recorder's names are not the run's own.
fn case_names(names: &RunNames) -> Result<Vec<(String, String)>, String> {
    let control = names
        .schema
        .strip_prefix(CONTROL_SCHEMA_PREFIX)
        .is_some_and(|suffix| {
            suffix.len() == CONTROL_SUFFIX_LENGTH
                && suffix
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        });
    if !control && !names.schema.starts_with(RUN_SCHEMA_PREFIX) {
        return Err(format!(
            "the case ran in schema `{}`, not one of the recorder's",
            names.schema
        ));
    }
    let mut pairs: Vec<(String, String)> = vec![
        (names.schema.clone(), CASE_SCHEMA.to_owned()),
        (names.home_catalog.clone(), HOME_CATALOG.to_owned()),
    ];
    for (case_name, run_name) in &names.created {
        let numbered = case_name
            .strip_prefix(CREATED_NAME_KINDS)
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
        if !numbered || *run_name != format!("{}_{case_name}", names.schema) {
            return Err(format!(
                "the recorder names `{case_name}` as `{run_name}`, where a case's own schema or catalog is `s<n>` or `c<n>`, run as its schema followed by `_` and that name"
            ));
        }
        pairs.push((run_name.clone(), case_name.clone()));
    }
    Ok(pairs)
}

/// `rows` with each name the case ran under written as the receipt writes it, in name columns, and each fact as `case_fact_cell` writes it, in fact columns; or why a cell cannot be recorded: one naming an object of another run or case, or holding an address or a path.
fn with_case_names(rows: &JournalProbe, names: &[(&str, &str)]) -> Result<JournalProbe, String> {
    if let Some(column) = rows
        .columns
        .iter()
        .find(|column| unrecorded_column(&column.name))
    {
        return Err(format!(
            "the returned rows hold column `{}`, which names a person, a service or compute, never recorded",
            column.name
        ));
    }
    let columns: Vec<&str> = rows
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    let named: Vec<bool> = columns
        .iter()
        .map(|column| is_name_column(column))
        .collect();
    let mut written = rows.clone();
    for row in &mut written.rows {
        *row = case_fact_row(&columns, row, names);
        for (cell, named) in row.iter_mut().zip(&named) {
            let Some(text) = cell.as_mut() else {
                continue;
            };
            if *named {
                *text = case_name_cell(text, names);
            }
            if SCHEMA_PREFIXES.iter().any(|prefix| text.contains(prefix)) {
                return Err(format!(
                    "a returned cell `{text}` names an object of another run or case"
                ));
            }
            if masked(text)? != *text {
                return Err(
                    "a returned cell holds an address, a path or an id, which evidence never records"
                        .to_owned(),
                );
            }
        }
    }
    Ok(written)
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

/// One statement's outcome as the receipt records it, or why its error is no case outcome, such as one answering the recording's environment.
fn statement_outcome(
    statement: &JournalStatement,
    names: &[(&str, &str)],
) -> Result<StatementOutcome, String> {
    match (statement.state.as_str(), &statement.error) {
        (SUCCEEDED, None) => Ok(StatementOutcome {
            outcome: StatementResult::Done,
            affected_rows: statement.affected_rows,
            command: statement.command.clone(),
            error: None,
            returned: None,
            no_result_set: false,
        }),
        (FAILED, Some(error)) => {
            let failure = recorded_failure(error, names)?;
            if let Some(why) = &failure.environment {
                return Err(format!(
                    "an effect statement's error answers the recording's environment, not the case: {why}"
                ));
            }
            Ok(StatementOutcome {
                outcome: StatementResult::Error,
                affected_rows: None,
                command: None,
                error: Some(failure),
                returned: None,
                no_result_set: false,
            })
        }
        (state, _) => Err(format!("an effect statement ended {state}")),
    }
}

/// One probe reading as the receipt names it and its Arrow file, checked to read back as the result `base` describes.
fn probe_rows(probe: &JournalProbe, base: &ResultMetadata) -> Result<(ProbeRows, Vec<u8>), String> {
    if probe.row_count != probe.rows.len() {
        return Err(format!(
            "the journal holds {} probe rows where the API returned {}",
            probe.rows.len(),
            probe.row_count
        ));
    }
    let (arrow, rows) = text_arrow(&probe.columns, &probe.rows)?;
    let read = ProbeRows {
        columns: probe.columns.iter().map(warehouse_column).collect(),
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
    if let Some(Err(error)) = databricks_evidence().recorded_result(&probed, &rows) {
        return Err(format!("a probe does not read back: {error}"));
    }
    Ok((read, arrow))
}

/// Writes effect case `case`'s receipt and probe Arrow files from `row`, then its metadata, so a result is never half written; or says why `row` records none.
pub(crate) fn write_effect(
    (case, effect, row): (&PendingCase, &PendingEffect, &JournalRow),
    (results, warehouse_version): (&Path, &str),
) -> Result<RowImport, EvidenceError> {
    let imported = match imported_effect((case, effect, row), warehouse_version) {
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

/// `value` as pretty JSON ending in a line break.
fn pretty<T: serde::Serialize>(value: &T) -> Result<String, EvidenceError> {
    serde_json::to_string_pretty(value)
        .map(|text| text + "\n")
        .map_err(|error| EvidenceError::Io(error.to_string()))
}

/// Whether `column` names a person, a service or compute, compared without case.
fn unrecorded_column(column: &str) -> bool {
    UNRECORDED_COLUMNS
        .iter()
        .any(|unrecorded| unrecorded.eq_ignore_ascii_case(column))
}

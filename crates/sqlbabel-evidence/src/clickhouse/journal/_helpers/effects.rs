//! One journal line of a ClickHouse effect case as its metadata, receipt and probe Arrow files.

use sqlbabel_syntax_clickhouse::scan::main::scan::scan;
use std::path::Path;

use crate::clickhouse::journal::_helpers::outcomes::{
    create_new, metadata, recorded_failure, text_arrow, warehouse_column,
};
use crate::clickhouse::journal::constants::{
    CLICKHOUSE_EFFECT_CONNECTOR, COUNTED_COMMANDS, FAILED, SUCCEEDED,
};
use crate::clickhouse::journal::models::{
    JournalEffect, JournalProbe, JournalRow, JournalStatement, RowImport,
};
use crate::clickhouse::profile::main::clickhouse_evidence::clickhouse_evidence;
use crate::constants::EVIDENCE_FORMAT;
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::pending::models::{PendingCase, PendingEffect};
use crate::results::main::content_sha256::content_sha256;
use crate::results::models::{
    EffectReceipt, ProbeReceipt, ProbeRows, RecordedOutcome, ResultMetadata, StatementOutcome,
    StatementResult,
};

/// An effect result ready to write: its metadata, its receipt and each probe's Arrow files before and after.
struct ImportedEffect {
    metadata: ResultMetadata,
    receipt: EffectReceipt,
    probes: Vec<(Vec<u8>, Vec<u8>)>,
}

/// Writes effect case `case`'s probe Arrow files and receipt from `row`, then its metadata, so a result is never half written; or says why `row` records none.
pub(crate) fn write_effect(
    (case, effect, row): (&PendingCase, &PendingEffect, &JournalRow),
    (results, server_version): (&Path, &str),
) -> Result<RowImport, EvidenceError> {
    let imported = match imported_effect((case, effect, row), server_version) {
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
    server_version: &str,
) -> Result<ImportedEffect, String> {
    if effect.returning {
        return Err("no ClickHouse recording keeps the rows effect statements return".to_owned());
    }
    let journal = match (row.state.as_str(), &row.effect) {
        (SUCCEEDED, Some(journal)) => journal,
        (SUCCEEDED, None) => {
            return Err("the journal records no effect for an effect case".to_owned());
        }
        (state, _) => {
            let reason = row.error.as_ref().map_or_else(String::new, |error| {
                format!(": code {} {} {}", error.code, error.name, error.message)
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
    let base = ResultMetadata {
        connector: CLICKHOUSE_EFFECT_CONNECTOR.to_owned(),
        ..metadata((case, row), None, (None, server_version))
    };
    let outcomes = journal
        .statements
        .iter()
        .zip(&effect.statements)
        .map(statement_outcome)
        .collect::<Result<Vec<StatementOutcome>, String>>()?;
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

/// The statement type of converted statement `sql`, which ClickHouse's HTTP answer does not name.
fn command(sql: &str) -> Option<&'static str> {
    let tokens = scan(sql);
    let upper: Vec<String> = tokens
        .iter()
        .map(|t| t.value.to_ascii_uppercase())
        .collect();
    let words: Vec<&str> = upper.iter().map(String::as_str).collect();
    let ctas = words.windows(2).any(|pair| pair == ["AS", "SELECT"]);
    match words.as_slice() {
        ["INSERT", "INTO", ..] => Some("INSERT"),
        ["UPDATE", ..] => Some("UPDATE"),
        ["DELETE", "FROM", ..] => Some("DELETE"),
        ["ATTACH", "TABLE", ..] => Some("ATTACH TABLE"),
        ["DETACH", "TABLE", ..] => Some("DETACH TABLE"),
        ["EXCHANGE", "TABLES", ..] => Some("EXCHANGE TABLES"),
        ["CREATE", "TABLE", ..] | ["CREATE", "OR", "REPLACE", "TABLE", ..] if ctas => {
            Some("CREATE TABLE AS")
        }
        ["CREATE", "TABLE", ..] => Some("CREATE TABLE"),
        ["CREATE", "OR", "REPLACE", "TABLE", ..] => Some("CREATE OR REPLACE TABLE"),
        ["ALTER", "TABLE", _, "UPDATE", ..] => Some("ALTER TABLE UPDATE"),
        ["ALTER", "TABLE", _, "DELETE", ..] => Some("ALTER TABLE DELETE"),
        ["ALTER", "TABLE", _, "ATTACH", "PARTITION", ..] => Some("ALTER TABLE ATTACH PARTITION"),
        ["ALTER", "TABLE", _, "DETACH", "PARTITION", ..] => Some("ALTER TABLE DETACH PARTITION"),
        ["ALTER", "TABLE", _, "DROP", "PARTITION", ..] => Some("ALTER TABLE DROP PARTITION"),
        ["ALTER", "TABLE", _, "MOVE", "PARTITION", ..] => Some("ALTER TABLE MOVE PARTITION"),
        ["ALTER", "TABLE", _, "REPLACE", "PARTITION", ..] => Some("ALTER TABLE REPLACE PARTITION"),
        ["ALTER", "TABLE", _, "CLEAR", "COLUMN", ..] => Some("ALTER TABLE CLEAR COLUMN"),
        ["ALTER", "TABLE", _, "MATERIALIZE", "COLUMN", ..] => {
            Some("ALTER TABLE MATERIALIZE COLUMN")
        }
        ["ALTER", "TABLE", _, "MODIFY", "COMMENT", ..] => Some("ALTER TABLE MODIFY COMMENT"),
        ["ALTER", "TABLE", _, "MODIFY", "SAMPLE", "BY", ..] => Some("ALTER TABLE MODIFY SAMPLE BY"),
        ["ALTER", "TABLE", _, "REMOVE", "SAMPLE", "BY", ..] => Some("ALTER TABLE REMOVE SAMPLE BY"),
        ["ALTER", "TABLE", _, "MODIFY", "TTL", ..] => Some("ALTER TABLE MODIFY TTL"),
        ["ALTER", "TABLE", _, "REMOVE", "TTL", ..] => Some("ALTER TABLE REMOVE TTL"),
        ["ALTER", "TABLE", _, "MODIFY", "QUERY", ..] => Some("ALTER TABLE MODIFY QUERY"),
        ["ALTER", "TABLE", _, "MODIFY", "SETTING", ..] => Some("ALTER TABLE MODIFY SETTING"),
        ["ALTER", "TABLE", _, "RESET", "SETTING", ..] => Some("ALTER TABLE RESET SETTING"),
        ["ALTER", "TABLE", _, "ADD", "CONSTRAINT", ..] => Some("ALTER TABLE ADD CONSTRAINT"),
        ["ALTER", "TABLE", _, "DROP", "CONSTRAINT", ..] => Some("ALTER TABLE DROP CONSTRAINT"),
        ["ALTER", "TABLE", _, "ADD", "INDEX", ..] => Some("ALTER TABLE ADD INDEX"),
        ["ALTER", "TABLE", _, "DROP", "INDEX", ..] => Some("ALTER TABLE DROP INDEX"),
        ["ALTER", "TABLE", _, "ADD", "PROJECTION", ..] => Some("ALTER TABLE ADD PROJECTION"),
        ["ALTER", "TABLE", _, "DROP", "PROJECTION", ..] => Some("ALTER TABLE DROP PROJECTION"),
        ["ALTER", "TABLE", _, "COMMENT", "COLUMN", ..] => Some("ALTER TABLE COMMENT COLUMN"),
        ["ALTER", "TABLE", _, "ADD", "COLUMN", tail @ ..] if tail.contains(&",") => {
            Some("ALTER TABLE")
        }
        ["ALTER", "TABLE", _, "ADD", "COLUMN", ..] => Some("ALTER TABLE ADD COLUMN"),
        ["ALTER", "TABLE", _, "DROP", "COLUMN", ..] => Some("ALTER TABLE DROP COLUMN"),
        ["ALTER", "TABLE", _, "RENAME", "COLUMN", ..] => Some("ALTER TABLE RENAME COLUMN"),
        ["ALTER", "TABLE", _, "MODIFY", "COLUMN", ..] => Some("ALTER TABLE MODIFY COLUMN"),
        ["RENAME", "TABLE", ..] => Some("RENAME TABLE"),
        ["CREATE", "MATERIALIZED", "VIEW", ..] => Some("CREATE MATERIALIZED VIEW"),
        ["CREATE", "VIEW", ..] | ["CREATE", "OR", "REPLACE", "VIEW", ..] => Some("CREATE VIEW"),
        ["CREATE", "DATABASE", ..] => Some("CREATE DATABASE"),
        ["TRUNCATE", "TABLE", ..] => Some("TRUNCATE TABLE"),
        ["DROP", "TABLE", ..] => Some("DROP TABLE"),
        ["DROP", "VIEW", ..] => Some("DROP VIEW"),
        _ => None,
    }
}

/// One statement's outcome as the receipt records it: a count only where `written_rows` is the rows stored, and an error only where it is the case's outcome.
fn statement_outcome(
    (statement, sql): (&JournalStatement, &String),
) -> Result<StatementOutcome, String> {
    let Some(command) = command(sql) else {
        return Err(format!("no statement type is known for {sql}"));
    };
    match (statement.state.as_str(), &statement.error) {
        (SUCCEEDED, None) => {
            let affected_rows = match COUNTED_COMMANDS.contains(&command) {
                true => Some(statement.written_rows.ok_or_else(|| {
                    format!("the journal records no written_rows for a {command} statement")
                })?),
                false => None,
            };
            Ok(StatementOutcome {
                outcome: StatementResult::Done,
                affected_rows,
                command: Some(command.to_owned()),
                error: None,
                returned: None,
                no_result_set: false,
            })
        }
        (FAILED, Some(error)) => Ok(StatementOutcome {
            outcome: StatementResult::Error,
            affected_rows: None,
            command: None,
            error: Some(recorded_failure(error)?),
            returned: None,
            no_result_set: false,
        }),
        (state, _) => Err(format!("an effect statement ended {state}")),
    }
}

/// One probe reading as the receipt names it and its Arrow file, checked to read back as the result `base` describes.
fn probe_rows(probe: &JournalProbe, base: &ResultMetadata) -> Result<(ProbeRows, Vec<u8>), String> {
    let (arrow, rows) = text_arrow((&probe.columns, &probe.rows), Some(probe.row_count))?;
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
    if let Some(Err(error)) = clickhouse_evidence().recorded_result(&probed, &rows) {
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

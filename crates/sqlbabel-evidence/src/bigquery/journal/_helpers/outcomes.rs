//! One journal statement as a result file pair, its cells kept as the text the jobs API wrote.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use arrow::array::{ArrayRef, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::ipc::writer::FileWriter;
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_policy::policy::models::EvidenceDialect;

use crate::bigquery::journal::constants::{
    BIGQUERY_CONNECTOR, FAILED, IMPORTER, RECORDABLE_REASONS, SUCCEEDED,
};
use crate::bigquery::journal::models::{JournalColumn, JournalFailure, JournalRow};
use crate::bigquery::profile::main::bigquery_evidence::bigquery_evidence;
use crate::clock::constants::MICROSECOND_DIGITS;
use crate::constants::{EVIDENCE_FORMAT, METADATA_EXTENSION};
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::pending::models::PendingCase;
use crate::results::main::content_sha256::content_sha256;
use crate::results::models::{
    ClockReadings, RecordedFailure, RecordedOutcome, ResultMetadata, WarehouseColumn,
};

/// A result ready to write: its metadata and, for rows, its Arrow file.
pub(crate) struct Imported {
    /// The metadata.
    pub(crate) metadata: ResultMetadata,
    /// The Arrow IPC file of text cells, absent for an error.
    pub(crate) arrow: Option<Vec<u8>>,
}

/// Every BigQuery pending case in `pending`, grouped by the SHA-256 of its source SQL.
pub(crate) fn pending_by_sql(
    pending: &Path,
) -> Result<HashMap<String, Vec<PendingCase>>, EvidenceError> {
    let io = |error: std::io::Error| EvidenceError::Io(format!("{}: {error}", pending.display()));
    let mut cases: HashMap<String, Vec<PendingCase>> = HashMap::new();
    for entry in std::fs::read_dir(pending).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some(METADATA_EXTENSION) {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(io)?;
        let case: PendingCase = serde_json::from_str(&text)
            .map_err(|error| EvidenceError::Io(format!("{}: {error}", path.display())))?;
        if case.source_dialect == EvidenceDialect::Bigquery.name() {
            cases
                .entry(content_sha256(case.source_sql.as_bytes()))
                .or_default()
                .push(case);
        }
    }
    Ok(cases)
}

/// `case`'s result from `row`, checked to read back; or why `row` records no case outcome.
pub(crate) fn imported(
    (case, row): (&PendingCase, &JournalRow),
    engine_version: &str,
) -> Result<Imported, String> {
    if row.bytes_billed != 0 {
        return Err(format!("the job billed {} bytes", row.bytes_billed));
    }
    match (row.state.as_str(), &row.error) {
        (SUCCEEDED, None) => {
            let (arrow, rows) = text_arrow((&row.columns, &row.rows), row.row_count)?;
            let digest = Some(content_sha256(&arrow));
            let mut metadata = metadata((case, row), None, (digest, engine_version));
            metadata.clock = clock_readings(case, row)?;
            if let Some(Err(error)) = bigquery_evidence().recorded_result(&metadata, &rows) {
                return Err(error.to_string());
            }
            Ok(Imported {
                metadata,
                arrow: Some(arrow),
            })
        }
        (FAILED, Some(error)) if case.clock.is_none() && row.clock.is_none() => {
            let failure = recorded_failure(error)?;
            Ok(Imported {
                metadata: metadata((case, row), Some(failure), (None, engine_version)),
                arrow: None,
            })
        }
        (state, _) => Err(format!("the statement ended {state}")),
    }
}

/// BigQuery reports every time, datetime and timestamp to microsecond precision.
fn clock_readings(case: &PendingCase, row: &JournalRow) -> Result<Option<ClockReadings>, String> {
    match (case.clock, row.clock) {
        (None, None) => Ok(None),
        (Some(_), Some(clock)) if clock.before_micros <= clock.after_micros => {
            Ok(Some(ClockReadings {
                before_micros: clock.before_micros,
                after_micros: clock.after_micros,
                precisions: row
                    .columns
                    .iter()
                    .map(|column| {
                        matches!(column.type_name.as_str(), "TIME" | "DATETIME" | "TIMESTAMP")
                            .then_some(MICROSECOND_DIGITS)
                    })
                    .collect(),
            }))
        }
        (Some(_), Some(_)) => Err("the clock readings are reversed".to_owned()),
        (Some(_), None) => Err("the clock case has no clock readings".to_owned()),
        (None, Some(_)) => Err("a case without a clock bound has clock readings".to_owned()),
    }
}

/// `error` as a recorded failure, its reason kept where a SQLSTATE goes; or why it is no case outcome.
pub(crate) fn recorded_failure(error: &JournalFailure) -> Result<RecordedFailure, String> {
    if !RECORDABLE_REASONS.contains(&error.reason.as_str()) {
        return Err(format!(
            "BigQuery error ({}) is not a case outcome: {}",
            error.reason, error.message
        ));
    }
    Ok(RecordedFailure {
        environment: None,
        errno: None,
        sqlstate: Some(error.reason.clone()),
        message: Some(error.message.clone()),
    })
}

/// Writes `bytes` to `path`, which must not exist: results are append-only.
pub(crate) fn create_new(path: &Path, bytes: &[u8]) -> Result<(), EvidenceError> {
    let io = |error: std::io::Error| EvidenceError::Io(format!("{}: {error}", path.display()));
    let mut file = std::fs::File::create_new(path).map_err(io)?;
    file.write_all(bytes).map_err(io)
}

/// The metadata of `case`'s result from `row`, its Arrow file hashing to `arrow_sha256`.
pub(crate) fn metadata(
    (case, row): (&PendingCase, &JournalRow),
    error: Option<RecordedFailure>,
    (arrow_sha256, engine_version): (Option<String>, &str),
) -> ResultMetadata {
    let rows = error.is_none();
    let columns: Vec<WarehouseColumn> = match rows {
        true => row.columns.iter().map(warehouse_column).collect(),
        false => Vec::new(),
    };
    ResultMetadata {
        format: EVIDENCE_FORMAT,
        case_hash: case.case_hash.clone(),
        outcome: [RecordedOutcome::Error, RecordedOutcome::Rows][usize::from(rows)],
        recorder: format!("{IMPORTER} {}", env!("CARGO_PKG_VERSION")),
        connector: BIGQUERY_CONNECTOR.to_owned(),
        query_id_sha256: Some(row.job_id_sha256.clone()),
        warehouse_version: engine_version.to_owned(),
        duckdb_version: case.duckdb_version.clone(),
        recorded_at: row.recorded_at.clone(),
        session_parameters: case.session_parameters.clone(),
        effective_parameters: None,
        parameters_sha256: None,
        columns,
        row_count: rows.then_some(row.rows.len() as u64),
        arrow_sha256,
        error,
        source_dialect: EvidenceDialect::Bigquery,
        result_format: None,
        clock: None,
    }
}

pub(crate) fn warehouse_column(column: &JournalColumn) -> WarehouseColumn {
    WarehouseColumn {
        name: column.name.clone(),
        type_code: None,
        type_name: column.type_name.clone(),
        precision: None,
        scale: None,
        internal_size: None,
        nullable: None,
        sub_microsecond_checked: false,
    }
}

/// An Arrow IPC file of `rows`, one text column per result column, and the rows it holds; `row_count` is how many the API returned.
pub(crate) fn text_arrow(
    (described, rows): (&[JournalColumn], &[Vec<Option<String>>]),
    row_count: Option<usize>,
) -> Result<(Vec<u8>, ResultSet), String> {
    if row_count != Some(rows.len()) {
        return Err(format!(
            "the journal holds {} rows where the API returned {row_count:?}",
            rows.len(),
        ));
    }
    let width = described.len();
    if rows.iter().any(|cells| cells.len() != width) {
        return Err("a row does not hold one cell per column".to_owned());
    }
    let mut fields: Vec<Field> = Vec::with_capacity(width);
    let mut columns: Vec<ArrayRef> = Vec::with_capacity(width);
    for (index, column) in described.iter().enumerate() {
        fields.push(Field::new(&column.name, DataType::Utf8, true));
        let cells: StringArray = rows.iter().map(|cells| cells[index].as_deref()).collect();
        columns.push(Arc::new(cells));
    }
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(Arc::clone(&schema), columns).map_err(|e| e.to_string())?;
    let mut bytes: Vec<u8> = Vec::new();
    let mut writer = FileWriter::try_new(&mut bytes, &schema).map_err(|e| e.to_string())?;
    writer.write(&batch).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    drop(writer);
    let rows = ResultSet {
        schema,
        batches: vec![batch],
    };
    Ok((bytes, rows))
}

//! One journal statement as a result file pair, its cells kept as the text recorded.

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

use crate::constants::{
    EVIDENCE_FORMAT, METADATA_EXTENSION, RECORDABLE_SQLSTATE_CLASSES, SESSION_DEPENDENT_SQLSTATES,
};
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::pending::models::PendingCase;
use crate::postgres::journal::constants::{
    CLOCK_TYPE_STARTS, FAILED, IMPORTER, MICROSECOND_DIGITS, POSTGRES_CONNECTOR,
    POSTGRES_RECORDABLE_SQLSTATE_CLASSES, POSTGRES_RECORDABLE_SQLSTATES, SQLSTATE_CLASS_LENGTH,
    SQLSTATE_LENGTH, SUCCEEDED,
};
use crate::postgres::journal::models::{JournalColumn, JournalFailure, JournalRow};
use crate::postgres::profile::main::postgres_evidence::postgres_evidence;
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

/// Every PostgreSQL pending case in `pending`, grouped by the SHA-256 of its source SQL.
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
        if case.source_dialect == EvidenceDialect::Postgres.name() {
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
    server_version: &str,
) -> Result<Imported, String> {
    match (row.state.as_str(), &row.error) {
        (SUCCEEDED, None) => {
            let (arrow, rows) = text_arrow((&row.columns, &row.rows), row.row_count)?;
            let digest = Some(content_sha256(&arrow));
            let metadata = ResultMetadata {
                clock: clock_readings(case, row)?,
                ..metadata((case, row), None, (digest, server_version))
            };
            if let Some(Err(error)) = postgres_evidence().recorded_result(&metadata, &rows) {
                return Err(error.to_string());
            }
            Ok(Imported {
                metadata,
                arrow: Some(arrow),
            })
        }
        (FAILED, Some(error)) => {
            let failure = recorded_failure(error)?;
            Ok(Imported {
                metadata: metadata((case, row), Some(failure), (None, server_version)),
                arrow: None,
            })
        }
        (state, _) => Err(format!("the statement ended {state}")),
    }
}

/// A clock case's readings, with each column's fractional-second digits as its type text writes them; `None` for any other case, and an error where a clock case lacks its readings or another case has some.
pub(crate) fn clock_readings(
    case: &PendingCase,
    row: &JournalRow,
) -> Result<Option<ClockReadings>, String> {
    match (case.clock, row.clock) {
        (None, None) => Ok(None),
        (Some(_), Some(clock)) if clock.before_micros <= clock.after_micros => {
            Ok(Some(ClockReadings {
                before_micros: clock.before_micros,
                after_micros: clock.after_micros,
                precisions: row.columns.iter().map(clock_precision).collect(),
            }))
        }
        (Some(_), Some(_)) => {
            Err("the clock reading after the query is before the one before it".to_owned())
        }
        (Some(_), None) => Err("the clock case has no clock readings".to_owned()),
        (None, Some(_)) => Err("a case without a clock bound has clock readings".to_owned()),
    }
}

/// The fractional-second digits of a time or timestamp column, from its type text such as `timestamp(3) with time zone`, six when it names none; `None` for any other column.
pub(crate) fn clock_precision(column: &JournalColumn) -> Option<u8> {
    let text = column.type_text.as_str();
    if !CLOCK_TYPE_STARTS
        .iter()
        .any(|start| text.starts_with(start))
    {
        return None;
    }
    match text.split_once('(').map(|(_, rest)| rest.split_once(')')) {
        None => Some(MICROSECOND_DIGITS),
        Some(Some((digits, _))) => match digits.as_bytes() {
            [digit @ b'0'..=b'9'] if digit - b'0' <= MICROSECOND_DIGITS => Some(digit - b'0'),
            _ => None,
        },
        Some(None) => None,
    }
}

/// `error` as a recorded failure, or why it is no case outcome: an error a session or the server's state could cause.
pub(crate) fn recorded_failure(error: &JournalFailure) -> Result<RecordedFailure, String> {
    let state = &error.sqlstate;
    let recordable = POSTGRES_RECORDABLE_SQLSTATES.contains(&state.as_str())
        || (state.len() == SQLSTATE_LENGTH
            && [
                RECORDABLE_SQLSTATE_CLASSES,
                POSTGRES_RECORDABLE_SQLSTATE_CLASSES,
            ]
            .concat()
            .contains(&&state[..SQLSTATE_CLASS_LENGTH])
            && !SESSION_DEPENDENT_SQLSTATES.contains(&state.as_str()));
    if !recordable {
        return Err(format!(
            "PostgreSQL error (SQLSTATE {state}) is not a case outcome: {}",
            error.message
        ));
    }
    Ok(RecordedFailure {
        environment: None,
        errno: None,
        sqlstate: Some(state.clone()),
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
    (arrow_sha256, server_version): (Option<String>, &str),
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
        connector: POSTGRES_CONNECTOR.to_owned(),
        query_id_sha256: None,
        warehouse_version: server_version.to_owned(),
        duckdb_version: case.duckdb_version.clone(),
        recorded_at: row.recorded_at.clone(),
        session_parameters: case.session_parameters.clone(),
        effective_parameters: None,
        parameters_sha256: None,
        columns,
        row_count: rows.then_some(row.rows.len() as u64),
        arrow_sha256,
        error,
        source_dialect: EvidenceDialect::Postgres,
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

/// An Arrow IPC file of `rows`, one text column per result column, and the rows it holds; `row_count` is how many the server returned.
pub(crate) fn text_arrow(
    (described, rows): (&[JournalColumn], &[Vec<Option<String>>]),
    row_count: Option<usize>,
) -> Result<(Vec<u8>, ResultSet), String> {
    if row_count != Some(rows.len()) {
        return Err(format!(
            "the journal holds {} rows where the server returned {row_count:?}",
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

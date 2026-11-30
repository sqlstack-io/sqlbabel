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

use crate::clickhouse::journal::constants::{
    CLICKHOUSE_CONNECTOR, FAILED, IMPORTER, OTHER_OUTCOME_CODES, SUCCEEDED,
};
use crate::clickhouse::journal::models::{JournalColumn, JournalFailure, JournalRow};
use crate::clickhouse::profile::_helpers::type_names::canonical_type;
use crate::clickhouse::profile::constants::{CODE_KINDS, PARSE_TEXT_CODE};
use crate::clickhouse::profile::main::clickhouse_evidence::clickhouse_evidence;
use crate::constants::{EVIDENCE_FORMAT, METADATA_EXTENSION};
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::pending::models::PendingCase;
use crate::results::main::content_sha256::content_sha256;
use crate::results::models::{RecordedFailure, RecordedOutcome, ResultMetadata, WarehouseColumn};

/// A result ready to write: its metadata and, for rows, its Arrow file.
pub(crate) struct Imported {
    /// The metadata.
    pub(crate) metadata: ResultMetadata,
    /// The Arrow IPC file of text cells, absent for an error.
    pub(crate) arrow: Option<Vec<u8>>,
}

/// Every ClickHouse pending case in `pending`, grouped by the SHA-256 of its source SQL.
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
        if case.source_dialect == EvidenceDialect::ClickHouse.name() {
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
            let metadata = metadata((case, row), None, (digest, server_version));
            if let Some(Err(error)) = clickhouse_evidence().recorded_result(&metadata, &rows) {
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

/// `error` as a recorded failure, or why it is no case outcome: a code off the allow-list, such as a timeout, memory, cancellation or access error.
pub(crate) fn recorded_failure(error: &JournalFailure) -> Result<RecordedFailure, String> {
    let code = error.code;
    let recordable = code == PARSE_TEXT_CODE
        || CODE_KINDS.iter().any(|(known, _)| *known == code)
        || OTHER_OUTCOME_CODES.contains(&code);
    if !recordable {
        return Err(format!(
            "ClickHouse error (code {code} {}) is not a case outcome: {}",
            error.name, error.message
        ));
    }
    Ok(RecordedFailure {
        errno: Some(code),
        sqlstate: None,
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
fn metadata(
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
        connector: CLICKHOUSE_CONNECTOR.to_owned(),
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
        source_dialect: EvidenceDialect::ClickHouse,
        result_format: None,
    }
}

/// `column` as stored: its type under the canonical name the profile and the policy read, `Nullable(Decimal(9, 2))` as `DECIMAL(9,2)`, which a conversion's claimed types name.
fn warehouse_column(column: &JournalColumn) -> WarehouseColumn {
    WarehouseColumn {
        name: column.name.clone(),
        type_code: None,
        type_name: canonical_type(&column.type_name),
        precision: None,
        scale: None,
        internal_size: None,
        nullable: None,
        sub_microsecond_checked: false,
    }
}

/// An Arrow IPC file of `rows`, one text column per result column, and the rows it holds; `row_count` is how many the server returned.
fn text_arrow(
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

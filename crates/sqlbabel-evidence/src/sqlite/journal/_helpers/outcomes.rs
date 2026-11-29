//! One journal statement as a result file pair, each cell kept as its storage class and value.

use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use arrow::array::{ArrayRef, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::ipc::writer::FileWriter;
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_policy::policy::models::EvidenceDialect;

use crate::constants::{EVIDENCE_FORMAT, METADATA_EXTENSION};
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::pending::models::PendingCase;
use crate::results::main::content_sha256::content_sha256;
use crate::results::models::{RecordedFailure, RecordedOutcome, ResultMetadata, WarehouseColumn};
use crate::sqlite::journal::constants::{
    FAILED, IMPORTER, SQLITE_CONNECTOR, STEP_PHASE, SUCCEEDED,
};
use crate::sqlite::journal::models::JournalRow;
use crate::sqlite::profile::constants::{
    BLOB_CLASS, CLASS_SEPARATOR, CLASS_TYPES, INTEGER_CLASS, MIXED_TYPE, NULL_TYPE, REAL_CLASS,
    TEXT_CLASS,
};
use crate::sqlite::profile::main::sqlite_evidence::sqlite_evidence;

/// A result ready to write: its metadata and, for rows, its Arrow file.
pub(crate) struct Imported {
    /// The metadata.
    pub(crate) metadata: ResultMetadata,
    /// The Arrow IPC file of stored cells, absent for an error.
    pub(crate) arrow: Option<Vec<u8>>,
}

/// Every SQLite pending case in `pending`, grouped by the SHA-256 of its source SQL.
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
        if case.source_dialect == EvidenceDialect::Sqlite.name() {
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
    match (row.state.as_str(), &row.error) {
        (SUCCEEDED, None) => {
            let types = column_types((&row.columns, &row.rows))?;
            let (arrow, rows) = stored_arrow((&row.columns, &row.rows), row.row_count)?;
            let digest = Some(content_sha256(&arrow));
            let metadata = metadata((case, row), (None, types), (digest, engine_version));
            if let Some(Err(error)) = sqlite_evidence().recorded_result(&metadata, &rows) {
                return Err(error.to_string());
            }
            Ok(Imported {
                metadata,
                arrow: Some(arrow),
            })
        }
        (FAILED, Some(error)) => {
            if error.phase != STEP_PHASE {
                return Err(format!(
                    "SQLite rejected the statement while preparing it (code {}), not a case outcome: {}",
                    error.code, error.message
                ));
            }
            let failure = RecordedFailure {
                errno: Some(error.code),
                sqlstate: None,
                message: Some(error.message.clone()),
            };
            Ok(Imported {
                metadata: metadata(
                    (case, row),
                    (Some(failure), Vec::new()),
                    (None, engine_version),
                ),
                arrow: None,
            })
        }
        (state, _) => Err(format!("the statement ended {state}")),
    }
}

/// Writes `bytes` to `path`, which must not exist: results are append-only.
pub(crate) fn create_new(path: &Path, bytes: &[u8]) -> Result<(), EvidenceError> {
    let io = |error: std::io::Error| EvidenceError::Io(format!("{}: {error}", path.display()));
    let mut file = std::fs::File::create_new(path).map_err(io)?;
    file.write_all(bytes).map_err(io)
}

/// The result type of a column whose non-NULL cells all have `class`.
fn class_type(class: &str) -> String {
    CLASS_TYPES
        .iter()
        .find(|(known, _)| *known == class)
        .map_or(MIXED_TYPE, |(_, class_type)| class_type)
        .to_owned()
}

/// Each column's result type: the one storage class of its non-NULL cells, `NULL` when it has none, `MIXED` when it has several.
pub(crate) fn column_types(
    (columns, rows): (&[String], &[Vec<Option<String>>]),
) -> Result<Vec<String>, String> {
    let known = [INTEGER_CLASS, REAL_CLASS, TEXT_CLASS, BLOB_CLASS];
    let mut types: Vec<String> = Vec::with_capacity(columns.len());
    for index in 0..columns.len() {
        let mut classes: BTreeSet<&str> = BTreeSet::new();
        for cell in rows
            .iter()
            .filter_map(|cells| cells.get(index))
            .flatten()
        {
            let class = cell
                .split_once(CLASS_SEPARATOR)
                .map(|(class, _)| class)
                .filter(|class| known.contains(class))
                .ok_or_else(|| format!("`{cell}` names no storage class"))?;
            classes.insert(class);
        }
        let mut classes = classes.into_iter();
        types.push(match (classes.next(), classes.next()) {
            (None, _) => NULL_TYPE.to_owned(),
            (Some(class), None) => class_type(class),
            (Some(_), Some(_)) => MIXED_TYPE.to_owned(),
        });
    }
    Ok(types)
}

/// The metadata of `case`'s result from `row`, its columns typed `types`, its Arrow file hashing to `arrow_sha256`.
pub(crate) fn metadata(
    (case, row): (&PendingCase, &JournalRow),
    (error, types): (Option<RecordedFailure>, Vec<String>),
    (arrow_sha256, engine_version): (Option<String>, &str),
) -> ResultMetadata {
    let rows = error.is_none();
    let columns: Vec<WarehouseColumn> = classed_columns(&row.columns, types);
    ResultMetadata {
        format: EVIDENCE_FORMAT,
        case_hash: case.case_hash.clone(),
        outcome: [RecordedOutcome::Error, RecordedOutcome::Rows][usize::from(rows)],
        recorder: format!("{IMPORTER} {}", env!("CARGO_PKG_VERSION")),
        connector: SQLITE_CONNECTOR.to_owned(),
        query_id_sha256: None,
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
        source_dialect: EvidenceDialect::Sqlite,
        result_format: None,
    }
}

/// Result columns named `names`, typed `types`, as the metadata records them.
pub(crate) fn classed_columns(names: &[String], types: Vec<String>) -> Vec<WarehouseColumn> {
    names
        .iter()
        .zip(types)
        .map(|(name, type_name)| WarehouseColumn {
            name: name.clone(),
            type_code: None,
            type_name,
            precision: None,
            scale: None,
            internal_size: None,
            nullable: None,
            sub_microsecond_checked: false,
        })
        .collect()
}

/// An Arrow IPC file of stored cells, one text column per result column, and the rows it holds; `row_count` is how many rows the engine returned.
pub(crate) fn stored_arrow(
    (names, rows): (&[String], &[Vec<Option<String>>]),
    row_count: Option<usize>,
) -> Result<(Vec<u8>, ResultSet), String> {
    if row_count != Some(rows.len()) {
        return Err(format!(
            "the journal holds {} rows where the statement returned {row_count:?}",
            rows.len()
        ));
    }
    let width = names.len();
    if rows.iter().any(|cells| cells.len() != width) {
        return Err("a row does not hold one cell per column".to_owned());
    }
    let mut fields: Vec<Field> = Vec::with_capacity(width);
    let mut columns: Vec<ArrayRef> = Vec::with_capacity(width);
    for (index, name) in names.iter().enumerate() {
        fields.push(Field::new(name, DataType::Utf8, true));
        let cells: StringArray = rows
            .iter()
            .map(|cells| cells[index].as_deref())
            .collect();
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

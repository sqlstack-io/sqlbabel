//! SQLite results: each cell stored as its storage class and value, `integer:42`, each column typed by the one class its non-NULL cells have.

use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, AsArray, BinaryArray, Float64Array, Int64Array, NullArray, StringArray,
};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::comparison::models::{RecordedColumn, RecordedResult};
use sqlbabel_compare::values::models::ResultSet;

use crate::errors::EvidenceError;
use crate::results::models::ResultMetadata;
use crate::sqlite::profile::constants::{
    BLOB_CLASS, CLASS_SEPARATOR, CLASS_TYPES, INTEGER_CLASS, MIXED_TYPE, NULL_TYPE, REAL_CLASS,
    TEXT_CLASS,
};

/// How a SQLite column's cells decode, by the result type its cells' storage classes name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cells {
    /// Every non-NULL cell is an `integer`: a signed 64-bit integer.
    Integer,
    /// Every non-NULL cell is a `real`: a double, written as the shortest text that reads back exactly.
    Real,
    /// Every non-NULL cell is `text`.
    Text,
    /// Every non-NULL cell is a `blob`, written in hex.
    Blob,
    /// Every cell is NULL, which has no storage class.
    Null,
    /// The cells have more than one class; kept as stored, a type no DuckDB type equals.
    Mixed,
}

/// A SQLite result's rows, each stored column decoded by the class its result type names.
pub(crate) fn classed_result(
    metadata: &ResultMetadata,
    rows: &ResultSet,
) -> Result<RecordedResult, EvidenceError> {
    let label = &metadata.case_hash;
    let invalid = |message: String| EvidenceError::InvalidResult(format!("{label}: {message}"));
    let columns = &metadata.columns;
    if rows.schema.fields().len() != columns.len() {
        return Err(invalid(format!(
            "the Arrow file has {} columns, the metadata describes {}",
            rows.schema.fields().len(),
            columns.len()
        )));
    }
    let rows_read: usize = rows.batches.iter().map(RecordBatch::num_rows).sum();
    if metadata.row_count != Some(rows_read as u64) {
        return Err(invalid(format!(
            "the Arrow file has {rows_read} rows, the metadata says {:?}",
            metadata.row_count
        )));
    }
    let kinds: Vec<Cells> = columns
        .iter()
        .map(|column| cells(&column.type_name).map_err(invalid))
        .collect::<Result<_, _>>()?;
    let fields: Vec<Field> = columns
        .iter()
        .zip(&kinds)
        .map(|(column, kind)| Field::new(&column.name, data_type(*kind), true))
        .collect();
    let schema = Arc::new(Schema::new(fields));
    let mut batches: Vec<RecordBatch> = Vec::with_capacity(rows.batches.len());
    for batch in &rows.batches {
        let mut arrays: Vec<ArrayRef> = Vec::with_capacity(kinds.len());
        for ((array, kind), column) in batch.columns().iter().zip(&kinds).zip(columns) {
            let decoded = decoded(array.as_ref(), *kind).map_err(|message| {
                invalid(format!(
                    "column `{}` recorded as {}: {message}",
                    column.name, column.type_name
                ))
            })?;
            arrays.push(decoded);
        }
        let batch = RecordBatch::try_new(Arc::clone(&schema), arrays)
            .map_err(|error| invalid(error.to_string()))?;
        batches.push(batch);
    }
    let recorded_columns: Vec<RecordedColumn> = columns
        .iter()
        .map(|column| RecordedColumn {
            name: column.name.clone(),
            snowflake_type: column.type_name.clone(),
            sub_microsecond_checked: false,
        })
        .collect();
    Ok(RecordedResult {
        columns: recorded_columns,
        rows: ResultSet { schema, batches },
    })
}

/// How cells of the recorded type `type_name` decode, or why they cannot.
fn cells(type_name: &str) -> Result<Cells, String> {
    let kinds = [Cells::Integer, Cells::Real, Cells::Text, Cells::Blob];
    if let Some((_, kind)) = CLASS_TYPES
        .iter()
        .zip(kinds)
        .find(|((_, class_type), _)| *class_type == type_name)
    {
        return Ok(kind);
    }
    match type_name {
        NULL_TYPE => Ok(Cells::Null),
        MIXED_TYPE => Ok(Cells::Mixed),
        other => Err(format!("unknown SQLite result type {other}")),
    }
}

fn data_type(kind: Cells) -> DataType {
    match kind {
        Cells::Integer => DataType::Int64,
        Cells::Real => DataType::Float64,
        Cells::Text | Cells::Mixed => DataType::Utf8,
        Cells::Blob => DataType::Binary,
        Cells::Null => DataType::Null,
    }
}

fn decoded(array: &dyn Array, kind: Cells) -> Result<ArrayRef, String> {
    let stored: &StringArray = array
        .as_string_opt::<i32>()
        .ok_or_else(|| "the column is not stored as text".to_owned())?;
    Ok(match kind {
        Cells::Integer => Arc::new(Int64Array::from(each(stored, INTEGER_CLASS, |value| {
            value
                .parse::<i64>()
                .map_err(|error| format!("`{value}` is not a 64-bit integer: {error}"))
        })?)),
        Cells::Real => Arc::new(Float64Array::from(each(stored, REAL_CLASS, real)?)),
        Cells::Text => Arc::new(StringArray::from(each(stored, TEXT_CLASS, |value| {
            Ok(value.to_owned())
        })?)),
        Cells::Blob => Arc::new(BinaryArray::from_iter(each(stored, BLOB_CLASS, blob)?)),
        Cells::Null => {
            if stored.null_count() != stored.len() {
                return Err("a column recorded as NULL holds a value".to_owned());
            }
            Arc::new(NullArray::new(stored.len()))
        }
        Cells::Mixed => Arc::new(stored.clone()),
    })
}

/// Each stored cell of `class` decoded by `decode`; NULL stays NULL, a cell of another class fails.
fn each<T>(
    stored: &StringArray,
    class: &str,
    decode: impl Fn(&str) -> Result<T, String>,
) -> Result<Vec<Option<T>>, String> {
    let mut values: Vec<Option<T>> = Vec::with_capacity(stored.len());
    for cell in stored {
        let Some(cell) = cell else {
            values.push(None);
            continue;
        };
        let value = match cell.split_once(CLASS_SEPARATOR) {
            Some((found, value)) if found == class => value,
            _ => return Err(format!("`{cell}` is not a stored {class} cell")),
        };
        values.push(Some(decode(value)?));
    }
    Ok(values)
}

/// A `real` cell: digits that read back exactly, or SQLite's infinities; SQLite stores no NaN.
fn real(value: &str) -> Result<f64, String> {
    let parsed: f64 = value
        .parse()
        .map_err(|error| format!("`{value}` is not a double: {error}"))?;
    match parsed.is_nan() {
        true => Err(format!("`{value}` is a NaN, which SQLite never stores")),
        false => Ok(parsed),
    }
}

/// The bytes of a `blob` cell's hex.
fn blob(value: &str) -> Result<Vec<u8>, String> {
    if !value.is_ascii() || !value.len().is_multiple_of(2) {
        return Err(format!("`{value}` is not hex bytes"));
    }
    (0..value.len())
        .step_by(2)
        .map(|at| {
            u8::from_str_radix(&value[at..at + 2], 16)
                .map_err(|error| format!("`{value}`: {error}"))
        })
        .collect()
}

//! The rows a DuckDB replay of an effect statement returned, with DuckDB's own catalog and schema written as a receipt writes the source engine's.

use std::sync::Arc;

use arrow::array::{Array, ArrayRef, StringArray};
use arrow::compute::kernels::cast::cast;
use arrow::datatypes::DataType;
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::values::models::ResultSet;

use crate::constants::{DUCKDB_CASE_NAMES, NAME_COLUMNS};
use crate::results::main::case_name_cell::case_name_cell;

/// `rows` with each text cell of a name column written by the rule the receipt's names follow.
pub(crate) fn with_case_names(rows: &ResultSet) -> Result<ResultSet, String> {
    let named: Vec<bool> = rows
        .schema
        .fields()
        .iter()
        .map(|field| {
            matches!(
                field.data_type(),
                DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View
            ) && NAME_COLUMNS
                .iter()
                .any(|name| name.eq_ignore_ascii_case(field.name()))
        })
        .collect();
    let batches = rows
        .batches
        .iter()
        .map(|batch| {
            let columns = batch
                .columns()
                .iter()
                .zip(&named)
                .map(|(column, named)| match named {
                    true => case_name_column(column),
                    false => Ok(Arc::clone(column)),
                })
                .collect::<Result<Vec<ArrayRef>, String>>()?;
            RecordBatch::try_new(batch.schema(), columns).map_err(|error| error.to_string())
        })
        .collect::<Result<Vec<RecordBatch>, String>>()?;
    Ok(ResultSet {
        schema: Arc::clone(&rows.schema),
        batches,
    })
}

/// One text column with each cell's names written as the receipt writes them, in the column's own type.
fn case_name_column(column: &ArrayRef) -> Result<ArrayRef, String> {
    let texts = cast(column, &DataType::Utf8).map_err(|error| error.to_string())?;
    let texts = texts
        .as_any()
        .downcast_ref::<StringArray>()
        .ok_or_else(|| "a text column does not read as text".to_owned())?;
    let written: ArrayRef = Arc::new(
        texts
            .iter()
            .map(|cell| cell.map(|text| case_name_cell(text, DUCKDB_CASE_NAMES)))
            .collect::<StringArray>(),
    );
    cast(&written, column.data_type()).map_err(|error| error.to_string())
}

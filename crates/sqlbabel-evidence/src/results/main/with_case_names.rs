//! `with_case_names`: the rows a DuckDB replay of an effect statement returned, with DuckDB's own catalog and schema written as a receipt writes the source engine's.

use std::sync::Arc;

use arrow::array::{Array, ArrayRef, StringArray};
use arrow::compute::kernels::cast::cast;
use arrow::datatypes::DataType;
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::values::models::ResultSet;

use crate::constants::DUCKDB_CASE_NAMES;
use crate::results::main::case_name_cell::case_name_cell;
use crate::results::main::is_name_column::is_name_column;

/// `rows` with each text cell of a name column written by the rule the receipt's names follow.
pub fn with_case_names(rows: &ResultSet) -> Result<ResultSet, String> {
    let named: Vec<bool> = rows
        .schema
        .fields()
        .iter()
        .map(|field| {
            matches!(
                field.data_type(),
                DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View
            ) && is_name_column(field.name())
        })
        .collect();
    let mut batches: Vec<RecordBatch> = Vec::with_capacity(rows.batches.len());
    for batch in &rows.batches {
        let columns = batch
            .columns()
            .iter()
            .zip(&named)
            .map(|(column, named)| match named {
                true => case_name_column(column),
                false => Ok(Arc::clone(column)),
            })
            .collect::<Result<Vec<ArrayRef>, String>>()?;
        batches.push(
            RecordBatch::try_new(batch.schema(), columns).map_err(|error| error.to_string())?,
        );
    }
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
    let mut written: Vec<Option<String>> = Vec::with_capacity(texts.len());
    for cell in texts {
        written.push(cell.map(|text| case_name_cell(text, DUCKDB_CASE_NAMES)));
    }
    let written: ArrayRef = Arc::new(StringArray::from(written));
    cast(&written, column.data_type()).map_err(|error| error.to_string())
}

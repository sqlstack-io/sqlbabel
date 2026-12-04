//! One batch of the rows a DuckDB replay returned, its name and fact columns written as a receipt writes the source engine's.

use std::sync::Arc;

use arrow::array::{Array, ArrayRef, StringArray};
use arrow::compute::kernels::cast::cast;
use arrow::datatypes::DataType;
use arrow::record_batch::RecordBatch;

use crate::constants::DUCKDB_CASE_NAMES;
use crate::results::_helpers::facts::{fact_row, is_fact_column};
use crate::results::main::case_name_cell::case_name_cell;
use crate::results::main::is_name_column::is_name_column;

/// `batch`, whose columns are named `names`, with each text cell of a name column written as the receipt's names are, and with `facts`, each text cell of a fact column as its facts are.
pub(crate) fn written_batch(
    batch: &RecordBatch,
    names: &[&str],
    facts: bool,
) -> Result<RecordBatch, String> {
    let texts = text_columns(batch)?;
    let fact_rows = match facts && names.iter().any(|name| is_fact_column(name)) {
        true => Some(fact_rows(&texts, names)),
        false => None,
    };
    let mut columns: Vec<ArrayRef> = Vec::with_capacity(batch.num_columns());
    for (index, column) in batch.columns().iter().enumerate() {
        let named = is_name_column(names[index]);
        let fact = fact_rows.is_some() && is_fact_column(names[index]);
        let written = match (&texts[index], named || fact) {
            (Some(cells), true) => {
                let mut written: Vec<Option<String>> = Vec::with_capacity(cells.len());
                for row in 0..cells.len() {
                    let cell = match &fact_rows {
                        Some(rows) if fact => rows[row][index].clone(),
                        _ => text_cell(cells, row),
                    };
                    written.push(match (cell, named) {
                        (Some(cell), true) => Some(case_name_cell(&cell, DUCKDB_CASE_NAMES)),
                        (cell, _) => cell,
                    });
                }
                let written: ArrayRef = Arc::new(StringArray::from(written));
                cast(&written, column.data_type()).map_err(|error| error.to_string())?
            }
            _ => Arc::clone(column),
        };
        columns.push(written);
    }
    RecordBatch::try_new(batch.schema(), columns).map_err(|error| error.to_string())
}

/// Each column of `batch` as text where it is a text column.
fn text_columns(batch: &RecordBatch) -> Result<Vec<Option<StringArray>>, String> {
    let mut texts: Vec<Option<StringArray>> = Vec::with_capacity(batch.num_columns());
    for column in batch.columns() {
        let text = matches!(
            column.data_type(),
            DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View
        );
        texts.push(match text {
            true => Some(as_text(column)?),
            false => None,
        });
    }
    Ok(texts)
}

/// Every row of the text columns `texts`, named `names`, written by `fact_row`; a column of another type reads as null.
fn fact_rows(texts: &[Option<StringArray>], names: &[&str]) -> Vec<Vec<Option<String>>> {
    let length = texts.iter().flatten().map(Array::len).next().unwrap_or(0);
    let mut rows: Vec<Vec<Option<String>>> = Vec::with_capacity(length);
    for row in 0..length {
        let mut cells: Vec<Option<String>> = Vec::with_capacity(texts.len());
        for column in texts {
            cells.push(column.as_ref().and_then(|column| text_cell(column, row)));
        }
        rows.push(fact_row(names, &cells, DUCKDB_CASE_NAMES));
    }
    rows
}

/// The text of `cells` at `row`, or `None` where it is null.
fn text_cell(cells: &StringArray, row: usize) -> Option<String> {
    (!cells.is_null(row)).then(|| cells.value(row).to_owned())
}

/// One column's cells as text.
fn as_text(column: &ArrayRef) -> Result<StringArray, String> {
    let texts = cast(column, &DataType::Utf8).map_err(|error| error.to_string())?;
    texts
        .as_any()
        .downcast_ref::<StringArray>()
        .cloned()
        .ok_or_else(|| "a text column does not read as text".to_owned())
}

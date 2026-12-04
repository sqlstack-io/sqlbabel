//! `with_case_names`: the rows a DuckDB replay of an effect statement returned, with DuckDB's own catalog and schema written as a receipt writes the source engine's.

use std::sync::Arc;

use arrow::record_batch::RecordBatch;
use sqlbabel_compare::values::models::ResultSet;

use crate::results::_helpers::written_batch::written_batch;

/// `rows` with each text cell of a name column written by the rule the receipt's names follow, and with `facts`, each text cell of a fact column by the rule its facts follow.
pub fn with_case_names(rows: &ResultSet, facts: bool) -> Result<ResultSet, String> {
    let names: Vec<&str> = rows
        .schema
        .fields()
        .iter()
        .map(|field| field.name().as_str())
        .collect();
    let mut batches: Vec<RecordBatch> = Vec::with_capacity(rows.batches.len());
    for batch in &rows.batches {
        batches.push(written_batch(batch, &names, facts)?);
    }
    Ok(ResultSet {
        schema: Arc::clone(&rows.schema),
        batches,
    })
}

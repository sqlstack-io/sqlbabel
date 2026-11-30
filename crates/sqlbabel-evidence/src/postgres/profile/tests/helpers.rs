use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{Array, AsArray, StringArray};
use arrow::compute::cast;
use arrow::datatypes::{DataType, Field, Int64Type, Schema};
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::values::models::ResultSet;

use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::postgres::profile::main::postgres_evidence::postgres_evidence;
use crate::results::models::{RecordedOutcome, ResultMetadata, WarehouseColumn};

/// The column PostgreSQL wrote as `cells` of `type_name`, read as evidence, or why it cannot be.
pub(crate) fn read(type_name: &str, cells: &[&str]) -> Result<Arc<dyn Array>, EvidenceError> {
    let column = WarehouseColumn {
        name: "r".to_owned(),
        type_code: None,
        type_name: type_name.to_owned(),
        precision: None,
        scale: None,
        internal_size: None,
        nullable: None,
        sub_microsecond_checked: false,
    };
    let metadata = ResultMetadata {
        format: 1,
        case_hash: "case".to_owned(),
        outcome: RecordedOutcome::Rows,
        recorder: String::new(),
        connector: String::new(),
        query_id_sha256: None,
        warehouse_version: String::new(),
        duckdb_version: String::new(),
        recorded_at: String::new(),
        session_parameters: BTreeMap::new(),
        effective_parameters: None,
        parameters_sha256: None,
        columns: vec![column],
        row_count: Some(cells.len() as u64),
        arrow_sha256: None,
        error: None,
        source_dialect: Default::default(),
        result_format: None,
        clock: None,
    };
    let schema = Arc::new(Schema::new(vec![Field::new("r", DataType::Utf8, true)]));
    let batch = RecordBatch::try_new(
        Arc::clone(&schema),
        vec![Arc::new(StringArray::from(cells.to_vec()))],
    )
    .expect("a batch of text");
    let rows = ResultSet {
        schema,
        batches: vec![batch],
    };
    let result = postgres_evidence()
        .recorded_result(&metadata, &rows)
        .expect("PostgreSQL stores text")?;
    Ok(Arc::clone(result.rows.batches[0].column(0)))
}

/// The values of a date, time or timestamp column as DuckDB holds them: days or microseconds.
pub(crate) fn held_values(array: &dyn Array) -> Vec<i64> {
    let values = cast(array, &DataType::Int64).expect("a date or time casts to its integer");
    values.as_primitive::<Int64Type>().values().to_vec()
}

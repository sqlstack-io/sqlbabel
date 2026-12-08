use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{ArrayRef, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;
use arrow::util::display::array_value_to_string;
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_policy::policy::models::EvidenceDialect;

use crate::bigquery::profile::main::bigquery_evidence::bigquery_evidence;
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::results::models::{RecordedOutcome, ResultMetadata, WarehouseColumn};

/// The column BigQuery's jobs API returned as `cells` of `type_name`, read as evidence and each value written as Arrow displays it, or why it cannot be read.
pub(crate) fn read(type_name: &str, cells: &[Option<&str>]) -> Result<Vec<String>, EvidenceError> {
    let column = read_column(type_name, cells)?;
    Ok((0..column.len())
        .map(|row| array_value_to_string(&column, row).expect("a value displays"))
        .collect())
}

/// The column BigQuery's jobs API returned as `cells` of `type_name`, read as evidence, or why it cannot be read.
pub(crate) fn read_column(
    type_name: &str,
    cells: &[Option<&str>],
) -> Result<ArrayRef, EvidenceError> {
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
        source_dialect: EvidenceDialect::Bigquery,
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
    let result = bigquery_evidence()
        .recorded_result(&metadata, &rows)
        .expect("BigQuery stores cell text")?;
    Ok(Arc::clone(result.rows.batches[0].column(0)))
}

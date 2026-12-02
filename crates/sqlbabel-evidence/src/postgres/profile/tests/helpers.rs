use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use arrow::array::{Array, AsArray, StringArray};
use arrow::compute::cast;
use arrow::datatypes::{DataType, Field, Int64Type, Schema};
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_policy::policy::main::load_policy::load_policy;
use sqlbabel_policy::policy::models::Policy;

use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::postgres::profile::main::postgres_evidence::postgres_evidence;
use crate::results::models::{RecordedOutcome, ResultMetadata, WarehouseColumn};

/// The column PostgreSQL wrote as `cells` of `type_name`, read as evidence, or why it cannot be.
pub(crate) fn read(type_name: &str, cells: &[&str]) -> Result<Arc<dyn Array>, EvidenceError> {
    let result = recorded(type_name, cells)?;
    Ok(Arc::clone(result.rows.batches[0].column(0)))
}

/// The result PostgreSQL wrote as column `r` of `cells` of `type_name`, read as evidence, or why it cannot be.
pub(crate) fn recorded(type_name: &str, cells: &[&str]) -> Result<RecordedResult, EvidenceError> {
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
    postgres_evidence()
        .recorded_result(&metadata, &rows)
        .expect("PostgreSQL stores text")
}

/// Column `r` of DuckDB `VARCHAR` text, as a replay writes a converted query's text output.
pub(crate) fn replayed_text(cells: &[&str]) -> ResultSet {
    let schema = Arc::new(Schema::new(vec![Field::new("r", DataType::Utf8, true)]));
    let batch = RecordBatch::try_new(
        Arc::clone(&schema),
        vec![Arc::new(StringArray::from(cells.to_vec()))],
    )
    .expect("a batch of text");
    ResultSet {
        schema,
        batches: vec![batch],
    }
}

/// The repository's PostgreSQL policy.
pub(crate) fn postgres_policy() -> Policy {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-postgres.toml");
    load_policy(&path).expect("the PostgreSQL policy is valid")
}

/// The values of a date, time or timestamp column as DuckDB holds them: days or microseconds.
pub(crate) fn held_values(array: &dyn Array) -> Vec<i64> {
    let values = cast(array, &DataType::Int64).expect("a date or time casts to its integer");
    values.as_primitive::<Int64Type>().values().to_vec()
}

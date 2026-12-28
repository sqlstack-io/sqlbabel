use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::StringArray;
use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_compare::values::main::canonical_rows::canonical_rows;
use sqlbabel_compare::values::models::{CanonicalValue, ResultSet};
use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::cases::models::{CaseDefinition, Spelling};
use crate::clickhouse::profile::main::clickhouse_evidence::clickhouse_evidence;
use crate::clickhouse::profile::tests::test_types::Decoded;
use crate::dialects::types::EvidenceProfile;
use crate::results::models::{RecordedFailure, RecordedOutcome, ResultMetadata, WarehouseColumn};
use crate::reverse::types::ReverseTarget;

/// The SQL ClickHouse runs for the case written as the TOML table `case`.
pub(crate) fn source_sql(case: &str) -> String {
    let case: CaseDefinition = toml::from_str(case).expect("a case table");
    clickhouse_evidence()
        .source_sql(&case, Spelling::Source)
        .expect("ClickHouse writes its own SQL")
}

/// The kind of a ClickHouse error with `code` and `message`.
pub(crate) fn failure_kind(code: i64, message: &str) -> Option<Option<ErrorKind>> {
    clickhouse_evidence().failure_kind(&RecordedFailure {
        errno: Some(code),
        sqlstate: None,
        message: Some(message.to_owned()),
        environment: None,
    })
}

/// The column ClickHouse wrote as `cells` of `type_name`, read as evidence; `None` when it cannot be.
pub(crate) fn read(type_name: &str, cells: &[Option<&str>]) -> Option<Decoded> {
    read_recorded(type_name, cells, &[], None)
}

/// The column `r` ClickHouse wrote as `cells` of `type_name`, read as evidence with the `binary` columns its script recorded in hex.
pub(crate) fn read_recorded(
    type_name: &str,
    cells: &[Option<&str>],
    binary: &[String],
    result_format: Option<&str>,
) -> Option<Decoded> {
    let result = recorded(type_name, cells, binary, result_format)?;
    let values = canonical_rows(&result.rows)
        .expect("decoded cells are canonical")
        .into_iter()
        .map(|mut row| row.remove(0))
        .collect();
    Some(Decoded {
        canonical_type: result.columns[0].snowflake_type.clone(),
        data_type: result.rows.schema.field(0).data_type().clone(),
        values,
    })
}

/// Build the recorded column before comparison with a DuckDB replay.
pub(crate) fn recorded(
    type_name: &str,
    cells: &[Option<&str>],
    binary: &[String],
    result_format: Option<&str>,
) -> Option<RecordedResult> {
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
        result_format: result_format.map(str::to_owned),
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
    let result = clickhouse_evidence()
        .recorded_result(&metadata, &rows)
        .expect("ClickHouse stores text")
        .ok()?;
    clickhouse_evidence().decode_rows(result, binary).ok()
}

/// A column read back as `canonical_type`, held as `data_type`, with `values`.
pub(crate) fn decoded(
    canonical_type: &str,
    data_type: DataType,
    values: Vec<CanonicalValue>,
) -> Option<Decoded> {
    Some(Decoded {
        canonical_type: canonical_type.to_owned(),
        data_type,
        values,
    })
}

/// An exact number of `unscaled` digits, `scale` after the point.
pub(crate) fn number(unscaled: i128, scale: i8) -> CanonicalValue {
    CanonicalValue::Number { unscaled, scale }
}

/// A timestamp without a zone, `nanos` after 1970.
pub(crate) fn naive(nanos: i128) -> CanonicalValue {
    CanonicalValue::Timestamp { nanos, zone: None }
}

/// An instant `nanos` after 1970-01-01 00:00 UTC, labelled UTC as Arrow labels it.
pub(crate) fn utc(nanos: i128) -> CanonicalValue {
    CanonicalValue::Timestamp {
        nanos,
        zone: Some("UTC".to_owned()),
    }
}

//! PostgreSQL's text output of dates and times read as the values DuckDB holds.

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{Array, AsArray, StringArray};
use arrow::datatypes::{
    DataType, Date32Type, Field, Schema, Time64MicrosecondType, TimestampMicrosecondType,
};
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::values::models::ResultSet;

use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::postgres::profile::main::postgres_evidence::postgres_evidence;
use crate::results::models::{RecordedOutcome, ResultMetadata, WarehouseColumn};

fn read(type_name: &str, cells: &[&str]) -> Result<Arc<dyn Array>, EvidenceError> {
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

fn recorded(type_name: &str, cells: &[&str]) -> Arc<dyn Array> {
    read(type_name, cells).expect("the cells read")
}

#[test]
fn given_postgres_dates_when_read_then_they_are_duckdbs_days_with_its_infinities() {
    let dates = recorded(
        "DATE",
        &[
            "1970-01-01",
            "2000-03-01",
            "0001-12-25 BC",
            "5874897-12-31",
            "infinity",
            "-infinity",
        ],
    );
    let days: Vec<i32> = dates.as_primitive::<Date32Type>().values().to_vec();
    assert_eq!(
        days,
        [0, 11_017, -719_169, 2_145_042_905, i32::MAX, -i32::MAX]
    );
}

#[test]
fn given_postgres_times_and_timestamps_when_read_then_the_end_of_day_and_infinities_are_duckdbs() {
    let times = recorded("TIME", &["12:34:56.5", "24:00:00"]);
    assert_eq!(
        times
            .as_primitive::<Time64MicrosecondType>()
            .values()
            .to_vec(),
        [45_296_500_000, 86_400_000_000]
    );
    let instants = recorded(
        "TIMESTAMPTZ",
        &[
            "1970-01-01 00:00:01.25+00",
            "0001-12-31 23:59:59+00 BC",
            "infinity",
            "-infinity",
        ],
    );
    assert_eq!(
        instants
            .as_primitive::<TimestampMicrosecondType>()
            .values()
            .to_vec(),
        [1_250_000, -62_135_596_801_000_000, i64::MAX, -i64::MAX]
    );
    let naive = recorded("TIMESTAMP", &["12345-06-07 08:09:10.5"]);
    assert_eq!(
        naive
            .as_primitive::<TimestampMicrosecondType>()
            .values()
            .to_vec(),
        [327_416_976_550_500_000]
    );
    assert!(read("TIMESTAMPTZ", &["2016-07-30 12:34:56+02"]).is_err());
}

#[test]
fn given_a_date_postgres_does_not_write_when_read_then_it_fails() {
    for text in ["2024-02-30", "0000-01-01", "2024-1-1x"] {
        assert!(read("DATE", &[text]).is_err(), "{text}");
    }
}

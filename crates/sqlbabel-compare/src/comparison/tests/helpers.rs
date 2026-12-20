use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{
    ArrayRef, Date32Array, Decimal128Array, FixedSizeListBuilder, Float64Array, Float64Builder,
    Int64Array, Int64Builder, IntervalMonthDayNanoArray, ListBuilder, StringArray, StructArray,
    TimestampMicrosecondArray, TimestampNanosecondArray,
};
use arrow::datatypes::IntervalMonthDayNano;
use arrow::datatypes::{Field, Schema};
use arrow::record_batch::RecordBatch;
use sqlbabel_policy::policy::main::load_policy::load_policy;
use sqlbabel_policy::policy::models::{
    ColumnNameMatching, ComparatorPolicy, FloatUlps, NullOrder, TimestampTzComparison, TypeEquality,
};

use crate::comparison::main::compare_recordings::compare_recordings;
use crate::comparison::main::compare_with_members::compare_with_members;
use crate::comparison::main::compare_with_replay::compare_with_replay;
use crate::comparison::models::{MismatchKind, RecordedColumn, RecordedResult, RowOrder};
use crate::comparison::tests::test_types::{MembersTestCase, TestColumn};
use crate::values::models::ResultSet;

pub(crate) fn int64(values: &[Option<i64>]) -> ArrayRef {
    Arc::new(Int64Array::from(values.to_vec()))
}

pub(crate) fn decimal(values: &[Option<i128>], precision: u8, scale: i8) -> ArrayRef {
    Arc::new(
        Decimal128Array::from(values.to_vec())
            .with_precision_and_scale(precision, scale)
            .expect("valid decimal type"),
    )
}

pub(crate) fn float64(values: &[Option<f64>]) -> ArrayRef {
    Arc::new(Float64Array::from(values.to_vec()))
}

pub(crate) fn text(values: &[Option<&str>]) -> ArrayRef {
    Arc::new(StringArray::from(values.to_vec()))
}

pub(crate) fn date(values: &[Option<i32>]) -> ArrayRef {
    Arc::new(Date32Array::from(values.to_vec()))
}

pub(crate) fn timestamp_ns(values: &[Option<i64>], zone: &str) -> ArrayRef {
    Arc::new(TimestampNanosecondArray::from(values.to_vec()).with_timezone(zone))
}

pub(crate) fn timestamp_us(values: &[Option<i64>], zone: &str) -> ArrayRef {
    Arc::new(TimestampMicrosecondArray::from(values.to_vec()).with_timezone(zone))
}

/// Intervals of months, days and nanoseconds, as DuckDB exports them.
pub(crate) fn interval(values: &[Option<(i32, i32, i64)>]) -> ArrayRef {
    Arc::new(IntervalMonthDayNanoArray::from(
        values
            .iter()
            .map(|value| {
                value.map(|(months, days, nanos)| IntervalMonthDayNano::new(months, days, nanos))
            })
            .collect::<Vec<_>>(),
    ))
}

pub(crate) fn column(
    name: &'static str,
    snowflake_type: &'static str,
    values: ArrayRef,
) -> TestColumn {
    TestColumn {
        name,
        snowflake_type,
        values,
    }
}

fn result_set(columns: &[TestColumn]) -> ResultSet {
    let schema = Arc::new(Schema::new(
        columns
            .iter()
            .map(|column| Field::new(column.name, column.values.data_type().clone(), true))
            .collect::<Vec<_>>(),
    ));
    let batch = RecordBatch::try_new(
        schema.clone(),
        columns.iter().map(|column| column.values.clone()).collect(),
    )
    .expect("test columns have equal lengths");
    ResultSet {
        schema,
        batches: vec![batch],
    }
}

fn recorded(columns: &[TestColumn]) -> RecordedResult {
    RecordedResult {
        columns: columns
            .iter()
            .map(|column| RecordedColumn {
                name: column.name.to_owned(),
                snowflake_type: column.snowflake_type.to_owned(),
                sub_microsecond_checked: false,
            })
            .collect(),
        rows: result_set(columns),
    }
}

fn comparator(float64_ulps: u32) -> ComparatorPolicy {
    let equality = |snowflake: &str, duckdb: &str| TypeEquality {
        snowflake: snowflake.to_owned(),
        duckdb: duckdb.to_owned(),
        reason: "test".to_owned(),
        wider: Vec::new(),
        free: Default::default(),
    };
    ComparatorPolicy {
        column_names: ColumnNameMatching::CaseInsensitive,
        null_order: NullOrder::NullsLastOnAscFirstOnDesc,
        timestamp_tz: TimestampTzComparison::Instant,
        float_ulps: FloatUlps {
            float32: 0,
            float64: float64_ulps,
        },
        type_equality: vec![
            equality("NUMBER(p,s)", "DECIMAL(p,s)"),
            equality("VECTOR", "FIXED_ARRAY"),
            equality("FLOAT", "DOUBLE"),
            equality("VARCHAR(n)", "VARCHAR"),
            equality("DATE", "DATE"),
            equality("TIMESTAMP_TZ(p)", "TIMESTAMPTZ"),
            equality("INTERVAL", "INTERVAL"),
        ],
        float64_column_ulps: BTreeMap::new(),
    }
}

pub(crate) fn replay_mismatch(
    recorded_columns: &[TestColumn],
    replayed_columns: &[TestColumn],
    order: RowOrder,
    float64_ulps: u32,
) -> Option<MismatchKind> {
    compare_with_replay(
        &recorded(recorded_columns),
        &result_set(replayed_columns),
        order,
        &comparator(float64_ulps),
    )
    .err()
    .map(|mismatch| mismatch.kind)
}

/// [`replay_mismatch`] with exact floats except the columns `tolerated` widens, by position.
pub(crate) fn column_replay_mismatch(
    recorded_columns: &[TestColumn],
    replayed_columns: &[TestColumn],
    tolerated: &[(usize, u64)],
) -> Option<MismatchKind> {
    let mut comparator = comparator(0);
    comparator.float64_column_ulps = tolerated.iter().copied().collect();
    compare_with_replay(
        &recorded(recorded_columns),
        &result_set(replayed_columns),
        RowOrder::Ordered,
        &comparator,
    )
    .err()
    .map(|mismatch| mismatch.kind)
}

/// [`replay_mismatch`] under the comparator of the Databricks policy itself.
pub(crate) fn databricks_replay_mismatch(
    recorded_columns: &[TestColumn],
    replayed_columns: &[TestColumn],
    order: RowOrder,
) -> Option<MismatchKind> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../sqlbabel-policy/policy-databricks.toml");
    let policy = load_policy(&path).expect("the Databricks policy loads");
    compare_with_replay(
        &recorded(recorded_columns),
        &result_set(replayed_columns),
        order,
        &policy.comparator,
    )
    .err()
    .map(|mismatch| mismatch.kind)
}

/// [`replay_mismatch`] under the comparator of the DuckDB policy, whose recordings are BigQuery's.
pub(crate) fn duckdb_replay_mismatch(
    recorded_columns: &[TestColumn],
    replayed_columns: &[TestColumn],
) -> Option<MismatchKind> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../sqlbabel-policy/policy-duckdb.toml");
    let policy = load_policy(&path).expect("the DuckDB policy loads");
    compare_with_replay(
        &recorded(recorded_columns),
        &result_set(replayed_columns),
        RowOrder::Ordered,
        &policy.comparator,
    )
    .err()
    .map(|mismatch| mismatch.kind)
}

/// A struct column of the named fields `fields`, every row present.
pub(crate) fn structs(fields: &[(&str, ArrayRef)]) -> ArrayRef {
    Arc::new(StructArray::from(
        fields
            .iter()
            .map(|(name, values)| {
                (
                    Arc::new(Field::new(*name, values.data_type().clone(), true)),
                    values.clone(),
                )
            })
            .collect::<Vec<_>>(),
    ))
}

/// A list column whose elements are `elements`, split into lists of `sizes` items.
pub(crate) fn lists_of(elements: ArrayRef, sizes: &[i32]) -> ArrayRef {
    let mut offsets = vec![0];
    for size in sizes {
        offsets.push(offsets.last().copied().unwrap_or(0) + size);
    }
    let field = Arc::new(Field::new("l", elements.data_type().clone(), true));
    Arc::new(arrow::array::ListArray::new(
        field,
        arrow::buffer::OffsetBuffer::new(offsets.into()),
        elements,
        None,
    ))
}

/// A fixed-size list column of three doubles per row.
pub(crate) fn float64_triples(rows: &[[f64; 3]]) -> ArrayRef {
    let mut builder = FixedSizeListBuilder::new(Float64Builder::new(), 3);
    for row in rows {
        for value in row {
            builder.values().append_value(*value);
        }
        builder.append(true);
    }
    Arc::new(builder.finish())
}

/// [`replay_mismatch`] under the comparator of the PostgreSQL policy itself.
pub(crate) fn postgres_replay_mismatch(
    recorded_columns: &[TestColumn],
    replayed_columns: &[TestColumn],
) -> Option<MismatchKind> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../sqlbabel-policy/policy-postgres.toml");
    let policy = load_policy(&path).expect("the PostgreSQL policy loads");
    compare_with_replay(
        &recorded(recorded_columns),
        &result_set(replayed_columns),
        RowOrder::Ordered,
        &policy.comparator,
    )
    .err()
    .map(|mismatch| mismatch.kind)
}

pub(crate) fn recordings_mismatch(
    stored: &[TestColumn],
    fresh: &[TestColumn],
) -> Option<MismatchKind> {
    compare_recordings(&recorded(stored), &recorded(fresh), RowOrder::Ordered)
        .err()
        .map(|mismatch| mismatch.kind)
}

/// A list column of 64-bit integers, one list or NULL per row.
pub(crate) fn int64_lists(lists: &[Option<&[Option<i64>]>]) -> ArrayRef {
    let mut builder = ListBuilder::new(Int64Builder::new());
    builder.extend(lists.iter().map(|list| list.map(<[Option<i64>]>::to_vec)));
    Arc::new(builder.finish())
}

/// The mismatch of `test_case`, its column 1 a member column, under an exact comparator.
pub(crate) fn members_mismatch(test_case: &MembersTestCase) -> Option<MismatchKind> {
    compare_with_members(
        (
            &recorded(&test_case.recorded),
            &result_set(&test_case.replayed),
            &result_set(&test_case.members),
        ),
        test_case.order,
        &comparator(0),
    )
    .err()
    .map(|mismatch| mismatch.kind)
}

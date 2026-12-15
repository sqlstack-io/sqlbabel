//! BigQuery's cell text, read as the values DuckDB holds by each column's recorded type.

use std::path::Path;

use arrow::array::{Array, AsArray, Int64Array};
use arrow::compute::cast;
use arrow::datatypes::{DataType, TimeUnit};
use sqlbabel_compare::comparison::main::compare_with_replay::compare_with_replay;
use sqlbabel_compare::comparison::models::RowOrder;
use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::bigquery::profile::tests::helpers::{compared_type, read, read_column, recorded};
use crate::bigquery::profile::tests::test_types::{
    ComparedTypeTestCase, IntegerComparisonTestCase, RangeCellsTestCase, RecordedCellsTestCase,
    TimestampCellsTestCase,
};
use crate::replay::main::replay_reading_clock::replay_reading_clock;
use crate::replay::models::ReplaySettings;

#[test]
fn given_a_clocked_unsigned_result_when_compared_then_only_exact_digits_match() {
    let test_cases = [
        IntegerComparisonTestCase {
            description: "all 39 digits agree",
            digits: "340282366920938463463374607431768211455",
            expected_match: true,
        },
        IntegerComparisonTestCase {
            description: "a difference of one is visible",
            digits: "340282366920938463463374607431768211454",
            expected_match: false,
        },
        IntegerComparisonTestCase {
            description: "a signed wrap differs",
            digits: "-1",
            expected_match: false,
        },
    ];
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last".to_owned(),
    };
    let replay = replay_reading_clock(
        (
            &[],
            "SELECT '340282366920938463463374607431768211455'::UHUGEINT AS r",
        ),
        &settings,
    )
    .expect("query runs");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sqlbabel-policy/policy-duckdb.toml");
    let policy = load_policy(&path).expect("the reverse policy loads");
    for test_case in test_cases {
        let result = recorded("BIGNUMERIC", &[Some(test_case.digits)]).expect("digits decode");
        let comparison =
            compare_with_replay(&result, &replay.rows, RowOrder::Ordered, &policy.comparator);
        assert_eq!(
            comparison.is_ok(),
            test_case.expected_match,
            "{}: {comparison:?}",
            test_case.description
        );
    }
}

#[test]
fn given_bigquery_cell_text_when_read_then_each_column_holds_its_type_or_fails() {
    let test_cases = [
        RecordedCellsTestCase {
            description: "GEOGRAPHY keeps the exact WKT spelling and SQL NULL",
            type_name: "GEOGRAPHY",
            cells: &[Some("POINT(0 1e-06)"), None, Some("POINT(-180 90)")],
            expected_values: Some(&["POINT(0 1e-06)", "", "POINT(-180 90)"]),
        },
        RecordedCellsTestCase {
            description: "INT64 cells are 64-bit, NULL beside them",
            type_name: "INT64",
            cells: &[Some("43"), None, Some("-9223372036854775808")],
            expected_values: Some(&["43", "", "-9223372036854775808"]),
        },
        RecordedCellsTestCase {
            description: "FLOAT64 text in Java's spelling reads back exactly, the words and negative zero included",
            type_name: "FLOAT64",
            cells: &[
                Some("0.30000000000000004"),
                Some("4.9E-324"),
                Some("1.0E21"),
                Some("-0.0"),
                Some("NaN"),
                Some("-Infinity"),
            ],
            expected_values: Some(&[
                "0.30000000000000004",
                "5e-324",
                "1e21",
                "-0.0",
                "NaN",
                "-inf",
            ]),
        },
        RecordedCellsTestCase {
            description: "NUMERIC keeps nine digits after the point",
            type_name: "NUMERIC",
            cells: &[
                Some("2.5"),
                Some("-0.000000001"),
                Some("99999999999999999999999999999.999999999"),
            ],
            expected_values: Some(&[
                "2.500000000",
                "-0.000000001",
                "99999999999999999999999999999.999999999",
            ]),
        },
        RecordedCellsTestCase {
            description: "BOOL is true or false",
            type_name: "BOOL",
            cells: &[Some("true"), Some("false"), None],
            expected_values: Some(&["true", "false", ""]),
        },
        RecordedCellsTestCase {
            description: "BYTES are standard base64",
            type_name: "BYTES",
            cells: &[Some("Af8="), Some("")],
            expected_values: Some(&["01ff", ""]),
        },
        RecordedCellsTestCase {
            description: "STRING is kept as written",
            type_name: "STRING",
            cells: &[Some("a\\b")],
            expected_values: Some(&["a\\b"]),
        },
        RecordedCellsTestCase {
            description: "JSON is BigQuery's canonical text, its null apart from SQL's NULL",
            type_name: "JSON",
            cells: &[Some("{\"a\":[1.5,null],\"b\":1}"), Some("null"), None],
            expected_values: Some(&["{\"a\":[1.5,null],\"b\":1}", "null", ""]),
        },
        RecordedCellsTestCase {
            description: "DATE cells span BigQuery's years 1 to 9999",
            type_name: "DATE",
            cells: &[
                Some("2016-07-30"),
                Some("0001-01-01"),
                Some("9999-12-31"),
                None,
            ],
            expected_values: Some(&["2016-07-30", "0001-01-01", "9999-12-31", ""]),
        },
        RecordedCellsTestCase {
            description: "DATETIME cells keep their microseconds and no zone",
            type_name: "DATETIME",
            cells: &[
                Some("2016-07-30T12:34:56.123456"),
                Some("2016-07-30T12:34:56"),
            ],
            expected_values: Some(&["2016-07-30T12:34:56.123456", "2016-07-30T12:34:56"]),
        },
        RecordedCellsTestCase {
            description: "TIME cells keep their microseconds",
            type_name: "TIME",
            cells: &[Some("12:34:56.500000"), Some("00:00:00")],
            expected_values: Some(&["12:34:56.500", "00:00:00"]),
        },
        RecordedCellsTestCase {
            description: "a TIMESTAMP written as a date fails",
            type_name: "TIMESTAMP",
            cells: &[Some("2016-07-30 12:34:56+00")],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "a DATE that is no calendar day fails",
            type_name: "DATE",
            cells: &[Some("2016-02-30")],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "INTERVAL cells keep months, days and time apart, each with its own sign",
            type_name: "INTERVAL",
            cells: &[
                Some("1-2 3 4:5:6.789"),
                Some("-1-2 -3 -4:5:6.000001"),
                Some("0-0 0 0:0:0.000001000"),
                Some("0-0 0 25:0:0"),
                None,
            ],
            expected_values: Some(&[
                "14 mons 3 days 4 hours 5 mins 6.789000000 secs",
                "-14 mons -3 days -4 hours -5 mins -6.000001000 secs",
                "0.000001000 secs",
                "25 hours",
                "",
            ]),
        },
        RecordedCellsTestCase {
            description: "an INTERVAL with a part below a microsecond fails",
            type_name: "INTERVAL",
            cells: &[Some("0-0 0 0:0:0.000000100")],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "an INTERVAL without its day part fails",
            type_name: "INTERVAL",
            cells: &[Some("1-2 4:5:6")],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "a NUMERIC with ten digits after the point fails",
            type_name: "NUMERIC",
            cells: &[Some("0.0000000001")],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "a FLOAT64 spelt the way Rust writes infinity fails",
            type_name: "FLOAT64",
            cells: &[Some("inf")],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "a decimal in an INT64 column fails",
            type_name: "INT64",
            cells: &[Some("1.0")],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "an array's elements read by its element type, an empty array beside NULL",
            type_name: "ARRAY<INT64>",
            cells: &[Some(r#"[{"v": "1"}, {"v": "-7"}]"#), Some("[]"), None],
            expected_values: Some(&["[1, -7]", "[]", ""]),
        },
        RecordedCellsTestCase {
            description: "FLOAT64 elements read back exactly, the words included",
            type_name: "ARRAY<FLOAT64>",
            cells: &[Some(
                r#"[{"v": "0.30000000000000004"}, {"v": "-Infinity"}]"#,
            )],
            expected_values: Some(&["[0.30000000000000004, -inf]"]),
        },
        RecordedCellsTestCase {
            description: "a struct's fields read by name and type, a NULL field kept",
            type_name: "STRUCT<a INT64, b STRING>",
            cells: &[
                Some(r#"{"f": [{"v": "1"}, {"v": "x"}]}"#),
                Some(r#"{"f": [{"v": null}, {"v": "y"}]}"#),
                None,
            ],
            expected_values: Some(&["{a: 1, b: x}", "{a: , b: y}", ""]),
        },
        RecordedCellsTestCase {
            description: "an array of structs reads each element's fields",
            type_name: "ARRAY<STRUCT<x INT64, y STRING>>",
            cells: &[Some(
                r#"[{"v": {"f": [{"v": "1"}, {"v": "a"}]}}, {"v": {"f": [{"v": "2"}, {"v": "b"}]}}]"#,
            )],
            expected_values: Some(&["[{x: 1, y: a}, {x: 2, y: b}]"]),
        },
        RecordedCellsTestCase {
            description: "a DATE range reads as its bounds, an UNBOUNDED bound NULL and a NULL range NULL",
            type_name: "RANGE<DATE>",
            cells: &[
                Some("[2020-01-01, 2020-02-01)"),
                Some("[UNBOUNDED, 2020-02-01)"),
                Some("[UNBOUNDED, UNBOUNDED)"),
                None,
            ],
            expected_values: Some(&[
                "{lo: 2020-01-01, hi: 2020-02-01}",
                "{lo: , hi: 2020-02-01}",
                "{lo: , hi: }",
                "",
            ]),
        },
        RecordedCellsTestCase {
            description: "a DATETIME range keeps its bounds' microseconds",
            type_name: "RANGE<DATETIME>",
            cells: &[Some("[2020-01-01T10:00:00, 2020-01-01T12:30:00.500000)")],
            expected_values: Some(&["{lo: 2020-01-01T10:00:00, hi: 2020-01-01T12:30:00.500}"]),
        },
        RecordedCellsTestCase {
            description: "an array of ranges reads each element's bounds",
            type_name: "ARRAY<RANGE<DATE>>",
            cells: &[Some(
                r#"[{"v": "[2020-01-01, 2020-01-02)"}, {"v": "[2020-01-02, UNBOUNDED)"}]"#,
            )],
            expected_values: Some(&["[{lo: 2020-01-01, hi: 2020-01-02}, {lo: 2020-01-02, hi: }]"]),
        },
        RecordedCellsTestCase {
            description: "a range cell without its brackets fails",
            type_name: "RANGE<DATE>",
            cells: &[Some("2020-01-01, 2020-02-01")],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "a range of a type BigQuery ranges do not hold fails",
            type_name: "RANGE<INT64>",
            cells: &[Some("[1, 2)")],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "an array cell that is not the jobs API's JSON fails",
            type_name: "ARRAY<INT64>",
            cells: &[Some("[1")],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "a scalar where an array belongs fails",
            type_name: "ARRAY<INT64>",
            cells: &[Some(r#""1""#)],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "a struct cell with a field missing fails",
            type_name: "STRUCT<a INT64, b STRING>",
            cells: &[Some(r#"{"f": [{"v": "1"}]}"#)],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "an array of a type no DuckDB type equals fails",
            type_name: "ARRAY<BIGNUMERIC>",
            cells: &[Some(r#"[{"v": "1"}]"#)],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "a whole BIGNUMERIC preserves all 39 digits and NULL",
            type_name: "BIGNUMERIC",
            cells: &[Some("340282366920938463463374607431768211455"), None],
            expected_values: Some(&["340282366920938463463374607431768211455", ""]),
        },
        RecordedCellsTestCase {
            description: "a 39-digit integer above the BIGNUMERIC limit fails",
            type_name: "BIGNUMERIC",
            cells: &[Some("578960446186580977117854925043439539267")],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "a fractional BIGNUMERIC fails rather than rounding to an integer",
            type_name: "BIGNUMERIC",
            cells: &[Some("0.66666666666666666666666666666666666667")],
            expected_values: None,
        },
    ];
    for test_case in test_cases {
        let read = read(test_case.type_name, test_case.cells);
        assert_eq!(
            read.as_ref().ok().map(Vec::as_slice),
            test_case
                .expected_values
                .map(|values| values
                    .iter()
                    .map(|value| (*value).to_owned())
                    .collect::<Vec<_>>())
                .as_deref(),
            "{}: {read:?}",
            test_case.description
        );
    }
}

#[test]
fn given_bigquery_timestamp_cells_when_read_then_they_are_utc_microseconds() {
    let test_cases = [TimestampCellsTestCase {
        description: "microseconds since the epoch, before 1970 and NULL too",
        cells: &[Some("1469882096123456"), Some("-14831769600000000"), None],
        expected_type: DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
        expected_micros: &[
            Some(1_469_882_096_123_456),
            Some(-14_831_769_600_000_000),
            None,
        ],
    }];
    for test_case in test_cases {
        let column = read_column("TIMESTAMP", test_case.cells).expect("TIMESTAMP cells read");
        let micros = cast(&column, &DataType::Int64).expect("ticks read as integers");
        assert_eq!(
            (
                column.data_type(),
                micros.as_any().downcast_ref::<Int64Array>()
            ),
            (
                &test_case.expected_type,
                Some(&Int64Array::from(test_case.expected_micros.to_vec()))
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_bigquery_range_cells_when_read_then_each_is_the_struct_of_its_bounds() {
    let test_cases = [
        RangeCellsTestCase {
            description: "a NULL range is NULL, apart from the range unbounded at both ends, a range of two NULL bounds",
            type_name: "RANGE<DATE>",
            cells: &[
                None,
                Some("[UNBOUNDED, UNBOUNDED)"),
                Some("[2020-01-01, 2020-02-01)"),
            ],
            expected_bound_type: DataType::Date32,
            expected_rows: &[
                None,
                Some((None, None)),
                Some((Some("2020-01-01T00:00:00"), Some("2020-02-01T00:00:00"))),
            ],
        },
        RangeCellsTestCase {
            description: "a TIMESTAMP range's bounds are instants in UTC, an unbounded end NULL",
            type_name: "RANGE<TIMESTAMP>",
            cells: &[Some("[1577836800000000, UNBOUNDED)")],
            expected_bound_type: DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
            expected_rows: &[Some((Some("2020-01-01T00:00:00"), None))],
        },
    ];
    for test_case in test_cases {
        let column = read_column(test_case.type_name, test_case.cells).expect("range cells read");
        let range = column.as_struct();
        let bound_type = range.column(0).data_type().clone();
        let text = |bounds: &arrow::array::ArrayRef| {
            let instants = cast(bounds, &DataType::Timestamp(TimeUnit::Microsecond, None))
                .expect("bounds read as instants");
            cast(&instants, &DataType::Utf8).expect("bounds read as text")
        };
        let (lo, hi) = (text(range.column(0)), text(range.column(1)));
        let (lo, hi) = (lo.as_string::<i32>(), hi.as_string::<i32>());
        let mut rows: Vec<Option<(Option<&str>, Option<&str>)>> = Vec::new();
        for row in 0..range.len() {
            rows.push((!range.is_null(row)).then(|| {
                (
                    (!lo.is_null(row)).then(|| lo.value(row)),
                    (!hi.is_null(row)).then(|| hi.value(row)),
                )
            }));
        }
        let expected = test_case.expected_rows.to_vec();
        assert_eq!(
            (&bound_type, rows),
            (&test_case.expected_bound_type, expected),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_range_column_when_compared_then_it_reads_as_the_struct_of_its_bounds() {
    let test_cases = [
        ComparedTypeTestCase {
            description: "a RANGE compares as the struct of its bounds",
            type_name: "RANGE<DATE>",
            expected_type: "STRUCT<lo DATE, hi DATE>",
        },
        ComparedTypeTestCase {
            description: "a RANGE an array holds compares as the struct too",
            type_name: "ARRAY<RANGE<DATETIME>>",
            expected_type: "ARRAY<STRUCT<lo DATETIME, hi DATETIME>>",
        },
        ComparedTypeTestCase {
            description: "a RANGE field of a struct compares as the struct, its other fields unchanged",
            type_name: "STRUCT<r RANGE<TIMESTAMP>, n INT64>",
            expected_type: "STRUCT<r STRUCT<lo TIMESTAMP, hi TIMESTAMP>, n INT64>",
        },
        ComparedTypeTestCase {
            description: "a type holding no RANGE is unchanged",
            type_name: "INT64",
            expected_type: "INT64",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            compared_type(test_case.type_name),
            test_case.expected_type,
            "{}",
            test_case.description
        );
    }
}

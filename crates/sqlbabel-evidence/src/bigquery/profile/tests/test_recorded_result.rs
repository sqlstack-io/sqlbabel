//! BigQuery's cell text, read as the values DuckDB holds by each column's recorded type.

use arrow::array::{Array, AsArray, Int64Array};
use arrow::compute::cast;
use arrow::datatypes::{DataType, TimeUnit, TimestampMicrosecondType};

use crate::bigquery::profile::tests::helpers::{compared_type, read, read_column};
use crate::bigquery::profile::tests::test_types::{RecordedCellsTestCase, TimestampCellsTestCase};

#[test]
fn given_bigquery_cell_text_when_read_then_each_column_holds_its_type_or_fails() {
    let test_cases = [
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
            description: "BIGNUMERIC, wider than any DuckDB decimal, fails",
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
fn given_a_null_range_and_an_unbounded_one_when_read_then_only_the_null_one_is_null() {
    let column = read_column("RANGE<DATE>", &[None, Some("[UNBOUNDED, UNBOUNDED)")])
        .expect("range cells read");
    let range = column.as_struct();
    assert_eq!(
        (
            range.is_null(0),
            range.is_null(1),
            range.column(0).is_null(1),
            range.column(1).is_null(1)
        ),
        (true, false, true, true),
        "a NULL range is NULL; the range unbounded at both ends is a range of two NULL bounds"
    );
}

#[test]
fn given_a_timestamp_range_when_read_then_its_bounds_are_utc_microseconds() {
    let column = read_column("RANGE<TIMESTAMP>", &[Some("[1577836800000000, UNBOUNDED)")])
        .expect("range cells read");
    let range = column.as_struct();
    let start = range.column(0).as_primitive::<TimestampMicrosecondType>();
    assert_eq!(
        (start.value(0), start.timezone(), range.column(1).is_null(0)),
        (1_577_836_800_000_000, Some("UTC"), true),
        "the start is the instant in UTC and the unbounded end NULL"
    );
}

#[test]
fn given_a_range_column_when_compared_then_it_reads_as_the_struct_of_its_bounds() {
    let compared: Vec<String> = [
        "RANGE<DATE>",
        "ARRAY<RANGE<DATETIME>>",
        "STRUCT<r RANGE<TIMESTAMP>, n INT64>",
        "INT64",
    ]
    .into_iter()
    .map(compared_type)
    .collect();
    assert_eq!(
        compared,
        [
            "STRUCT<lo DATE, hi DATE>",
            "ARRAY<STRUCT<lo DATETIME, hi DATETIME>>",
            "STRUCT<r STRUCT<lo TIMESTAMP, hi TIMESTAMP>, n INT64>",
            "INT64",
        ],
        "each RANGE, nested or not, compares as the struct DuckDB holds; other types are unchanged"
    );
}

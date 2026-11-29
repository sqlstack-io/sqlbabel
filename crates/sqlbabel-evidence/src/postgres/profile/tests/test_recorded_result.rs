//! PostgreSQL's text output of dates and times read as the values DuckDB holds.

use arrow::array::AsArray;

use crate::postgres::profile::tests::helpers::{held_values, read};
use crate::postgres::profile::tests::test_types::RecordedCellsTestCase;

#[test]
fn given_postgres_dates_and_times_when_read_then_they_are_duckdbs_values_or_fail() {
    let test_cases = [
        RecordedCellsTestCase {
            description: "dates are days since 1970, BC before the year 1, the infinities DuckDB's largest",
            type_name: "DATE",
            cells: &[
                "1970-01-01",
                "2000-03-01",
                "0001-12-25 BC",
                "5874897-12-31",
                "infinity",
                "-infinity",
            ],
            expected_values: Some(&[
                0,
                11_017,
                -719_169,
                2_145_042_905,
                i32::MAX as i64,
                -(i32::MAX as i64),
            ]),
        },
        RecordedCellsTestCase {
            description: "a time may be the end of the day",
            type_name: "TIME",
            cells: &["12:34:56.5", "24:00:00"],
            expected_values: Some(&[45_296_500_000, 86_400_000_000]),
        },
        RecordedCellsTestCase {
            description: "a zoned timestamp is written in UTC, BC last, its infinities DuckDB's largest",
            type_name: "TIMESTAMPTZ",
            cells: &[
                "1970-01-01 00:00:01.25+00",
                "0001-12-31 23:59:59+00 BC",
                "infinity",
                "-infinity",
            ],
            expected_values: Some(&[1_250_000, -62_135_596_801_000_000, i64::MAX, -i64::MAX]),
        },
        RecordedCellsTestCase {
            description: "a timestamp may hold a five-digit year",
            type_name: "TIMESTAMP",
            cells: &["12345-06-07 08:09:10.5"],
            expected_values: Some(&[327_416_976_550_500_000]),
        },
        RecordedCellsTestCase {
            description: "a zoned timestamp written in another zone fails",
            type_name: "TIMESTAMPTZ",
            cells: &["2016-07-30 12:34:56+02"],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "a day its month lacks fails",
            type_name: "DATE",
            cells: &["2024-02-30"],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "the year 0, which PostgreSQL writes as 1 BC, fails",
            type_name: "DATE",
            cells: &["0000-01-01"],
            expected_values: None,
        },
        RecordedCellsTestCase {
            description: "a date with fields PostgreSQL does not write fails",
            type_name: "DATE",
            cells: &["2024-1-1x"],
            expected_values: None,
        },
    ];
    for test_case in test_cases {
        let values = read(test_case.type_name, test_case.cells).map(|array| held_values(&array));
        assert_eq!(
            values.is_ok(),
            test_case.expected_values.is_some(),
            "{}",
            test_case.description
        );
        assert_eq!(
            values.unwrap_or_default(),
            test_case.expected_values.unwrap_or_default(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_postgres_json_and_arrays_when_read_then_their_text_is_kept_as_written() {
    let test_cases: [(&str, &[&str]); 4] = [
        ("JSON", &["{\"b\": 1,  \"a\":2}", "[1, 2]"]),
        ("JSONB", &["{\"a\": 2, \"b\": 1}", "null"]),
        ("_TEXT", &["{a,\"b c\",NULL}", "{}"]),
        ("_INT4", &["{1,2,3}", "[0:1]={7,8}"]),
    ];
    for (type_name, cells) in test_cases {
        let array = read(type_name, cells).expect("the column reads");
        let texts: Vec<&str> = array.as_string::<i32>().iter().flatten().collect();
        assert_eq!(texts, cells, "{type_name}");
    }
}

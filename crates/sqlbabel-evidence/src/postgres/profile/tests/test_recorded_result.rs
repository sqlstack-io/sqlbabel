//! PostgreSQL's text output of dates and times read as the values DuckDB holds.

use arrow::array::AsArray;
use arrow::datatypes::DataType;
use sqlbabel_compare::comparison::main::compare_with_replay::compare_with_replay;
use sqlbabel_compare::comparison::models::RowOrder;

use crate::postgres::profile::tests::helpers::{
    held_values, postgres_policy, read, recorded, replayed_text,
};
use crate::postgres::profile::tests::test_types::{
    NumericCellsTestCase, RecordedCellsTestCase, RecordedTextTestCase, ReplayedTimetzTestCase,
};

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
    let test_cases = [
        RecordedTextTestCase {
            description: "json keeps its spacing and key order",
            type_name: "JSON",
            cells: &["{\"b\": 1,  \"a\":2}", "[1, 2]"],
            expected_texts: &["{\"b\": 1,  \"a\":2}", "[1, 2]"],
        },
        RecordedTextTestCase {
            description: "jsonb keeps the text PostgreSQL wrote",
            type_name: "JSONB",
            cells: &["{\"a\": 2, \"b\": 1}", "null"],
            expected_texts: &["{\"a\": 2, \"b\": 1}", "null"],
        },
        RecordedTextTestCase {
            description: "a text array keeps its quotes and NULL",
            type_name: "_TEXT",
            cells: &["{a,\"b c\",NULL}", "{}"],
            expected_texts: &["{a,\"b c\",NULL}", "{}"],
        },
        RecordedTextTestCase {
            description: "an integer array keeps its bounds",
            type_name: "_INT4",
            cells: &["{1,2,3}", "[0:1]={7,8}"],
            expected_texts: &["{1,2,3}", "[0:1]={7,8}"],
        },
        RecordedTextTestCase {
            description: "a numeric column holding NaN and the infinities keeps every value as written, the plain ones too",
            type_name: "NUMERIC",
            cells: &["NaN", "1.50", "Infinity", "-Infinity"],
            expected_texts: &["NaN", "1.50", "Infinity", "-Infinity"],
        },
        RecordedTextTestCase {
            description: "a numeric value of 39 significant digits keeps its column as written",
            type_name: "NUMERIC",
            cells: &["123456789012345678901234567890.123456789", "0.5"],
            expected_texts: &["123456789012345678901234567890.123456789", "0.5"],
        },
        RecordedTextTestCase {
            description: "a constrained numeric holding NaN keeps its column as written",
            type_name: "NUMERIC(10,2)",
            cells: &["NaN", "-3.25"],
            expected_texts: &["NaN", "-3.25"],
        },
        RecordedTextTestCase {
            description: "a record keeps its parenthesised fields",
            type_name: "RECORD",
            cells: &["(1,\"a b\")", "(,)"],
            expected_texts: &["(1,\"a b\")", "(,)"],
        },
        RecordedTextTestCase {
            description: "a geometric value keeps its points as PostgreSQL wrote them",
            type_name: "POLYGON",
            cells: &["((0,0),(1,1),(1,0))", "((-1.5,2e-05),(3,4))"],
            expected_texts: &["((0,0),(1,1),(1,0))", "((-1.5,2e-05),(3,4))"],
        },
        RecordedTextTestCase {
            description: "money keeps its currency sign and separators",
            type_name: "MONEY",
            cells: &["$1,234.50", "-$0.01"],
            expected_texts: &["$1,234.50", "-$0.01"],
        },
        RecordedTextTestCase {
            description: "an inet keeps its address and any prefix as PostgreSQL wrote them",
            type_name: "INET",
            cells: &["192.168.1.5/24", "::1"],
            expected_texts: &["192.168.1.5/24", "::1"],
        },
        RecordedTextTestCase {
            description: "a multirange keeps its bounds and brackets, the empty one too",
            type_name: "INT4MULTIRANGE",
            cells: &["{[1,3),[5,8)}", "{}"],
            expected_texts: &["{[1,3),[5,8)}", "{}"],
        },
        RecordedTextTestCase {
            description: "void, what pg_sleep returns, is the empty text",
            type_name: "VOID",
            cells: &[""],
            expected_texts: &[""],
        },
    ];
    for test_case in test_cases {
        let texts: Vec<String> = read(test_case.type_name, test_case.cells)
            .map(|array| {
                array
                    .as_string::<i32>()
                    .iter()
                    .flatten()
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(texts, test_case.expected_texts, "{}", test_case.description);
    }
}

#[test]
fn given_a_postgres_timetz_when_compared_with_duckdbs_text_then_the_time_and_offset_must_both_match()
 {
    let test_cases = [
        ReplayedTimetzTestCase {
            description: "the same times and offsets match",
            cells: &["10:00:00.5+05:30", "24:00:00-03:15:07"],
            replayed: &["10:00:00.5+05:30", "24:00:00-03:15:07"],
            expected_match: true,
        },
        ReplayedTimetzTestCase {
            description: "the same time at another offset fails",
            cells: &["10:00:00+02"],
            replayed: &["10:00:00+03"],
            expected_match: false,
        },
        ReplayedTimetzTestCase {
            description: "the same instant at another offset fails",
            cells: &["10:00:00+02"],
            replayed: &["09:00:00+01"],
            expected_match: false,
        },
    ];
    let comparator = postgres_policy().comparator;
    for test_case in test_cases {
        let recorded = recorded("TIMETZ", test_case.cells).expect("timetz is read as its text");
        let matched = compare_with_replay(
            &recorded,
            &replayed_text(test_case.replayed),
            RowOrder::Ordered,
            &comparator,
        )
        .is_ok();
        assert_eq!(
            matched, test_case.expected_match,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_postgres_numerics_when_read_then_only_values_a_38_digit_decimal_holds_are_decimals() {
    let test_cases = [
        NumericCellsTestCase {
            description: "38 significant digits, leading zeros and a sign stay a decimal",
            type_name: "NUMERIC",
            cells: &[
                "12345678901234567890.123456789012345678",
                "-0012.50",
                "0.000",
            ],
            expected_decimal: true,
        },
        NumericCellsTestCase {
            description: "a constrained numeric of plain values stays a decimal",
            type_name: "NUMERIC(10,2)",
            cells: &["-3.25", "12345678.90"],
            expected_decimal: true,
        },
        NumericCellsTestCase {
            description: "NaN keeps the column as text",
            type_name: "NUMERIC",
            cells: &["1", "NaN"],
            expected_decimal: false,
        },
        NumericCellsTestCase {
            description: "a 39th digit after the leading zeros keeps the column as text",
            type_name: "NUMERIC",
            cells: &["0.000000000000000000000000000000000000001"],
            expected_decimal: false,
        },
    ];
    for test_case in test_cases {
        let array = read(test_case.type_name, test_case.cells).expect("a numeric column is read");
        assert_eq!(
            matches!(array.data_type(), DataType::Decimal128(..)),
            test_case.expected_decimal,
            "{}",
            test_case.description
        );
    }
}

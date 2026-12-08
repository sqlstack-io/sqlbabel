//! BigQuery's cell text, read as the values DuckDB holds by each column's recorded type.

use crate::bigquery::profile::tests::helpers::read;
use crate::bigquery::profile::tests::test_types::RecordedCellsTestCase;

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
            description: "an array column fails",
            type_name: "ARRAY<INT64>",
            cells: &[Some("[1]")],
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

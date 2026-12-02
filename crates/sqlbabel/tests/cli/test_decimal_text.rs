use crate::helpers::{convert_streams, converted_first_value};
use crate::test_types::ValueTestCase;

#[test]
fn given_a_number_whose_precision_equals_its_scale_when_written_as_text_then_duckdb_keeps_the_leading_zero()
 {
    let test_cases = [
        ValueTestCase {
            description: "CAST to VARCHAR of a positive NUMBER(2,2)",
            sql: "SELECT CAST(CAST(0.5 AS NUMBER(2,2)) AS VARCHAR) AS t",
            expected_value: "0.50",
        },
        ValueTestCase {
            description: "TO_VARCHAR of a negative NUMBER(3,3)",
            sql: "SELECT TO_VARCHAR(CAST(-0.5 AS NUMBER(3,3))) AS t",
            expected_value: "-0.500",
        },
        ValueTestCase {
            description: "|| with a NUMBER(2,2)",
            sql: "SELECT 'x' || CAST(0.5 AS NUMBER(2,2)) AS t",
            expected_value: "x0.50",
        },
        ValueTestCase {
            description: "CONCAT with a negative NUMBER(3,3)",
            sql: "SELECT CONCAT('x', CAST(-0.5 AS NUMBER(3,3))) AS t",
            expected_value: "x-0.500",
        },
        ValueTestCase {
            description: "a NUMBER(2,2) in a VARIANT, read as text",
            sql: "SELECT TO_VARIANT(CAST(0.5 AS NUMBER(2,2)))::VARCHAR AS t",
            expected_value: "0.5",
        },
        ValueTestCase {
            description: "a negative NUMBER(3,3) in a VARIANT, read as text",
            sql: "SELECT TO_VARIANT(CAST(-0.5 AS NUMBER(3,3)))::VARCHAR AS t",
            expected_value: "-0.5",
        },
        ValueTestCase {
            description: "a NUMBER with a whole digit is written as before",
            sql: "SELECT TO_VARCHAR(CAST(0.5 AS NUMBER(3,2))) AS t",
            expected_value: "0.50",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_number_38_38_written_as_text_when_converting_then_it_is_refused() {
    let test_cases = [
        ValueTestCase {
            description: "TO_VARCHAR of a NUMBER(38,38)",
            sql: "SELECT TO_VARCHAR(CAST(0.5 AS NUMBER(38,38))) AS t",
            expected_value: "no wider DECIMAL",
        },
        ValueTestCase {
            description: "a NUMBER(38,38) in a VARIANT",
            sql: "SELECT TO_VARIANT(CAST(0.5 AS NUMBER(38,38))) AS t",
            expected_value: "no wider DECIMAL",
        },
    ];
    for test_case in test_cases {
        let (stdout, stderr) = convert_streams(test_case.sql, &["--no-config"]);
        assert!(
            stdout.is_empty() && stderr.contains(test_case.expected_value),
            "{}: {stdout}{stderr}",
            test_case.description
        );
    }
}

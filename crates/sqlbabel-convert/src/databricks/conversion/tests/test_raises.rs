//! Databricks functions that raise: the query's own RAISE_ERROR and ASSERT_TRUE, argument rejections, and IP readings no recording shows.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::models::{DatabricksType, Element};
use crate::databricks::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_a_function_that_raises_when_converted_then_duckdb_raises_as_databricks_does() {
    let test_cases = [
        ConvertTestCase {
            description: "IP_HOST of text rejects what is no address and raises loudly for shapes no recording shows",
            query: "SELECT ip_host(s) AS h, try_ip_host(s) AS t, ip_cidr_contains(s, s) AS c FROM input",
            expected_sql: &[
                "error('argument rejected: the value is no IP address or CIDR block')",
                "error('no recording shows how Databricks reads this IP address or CIDR block')",
                "list_transform([{'b': \"s\", 'a': \"s\"}], lambda ip_s:",
                "WHEN ip_b['v'] <> ip_h['v'] THEN FALSE",
            ],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::String,
                DatabricksType::Boolean,
            ],
        },
        ConvertTestCase {
            description: "RAISE_ERROR raises the user's message, null for NULL, as the query's own error",
            query: "SELECT raise_error(s) AS r FROM input",
            expected_sql: &[
                "CAST(error('raised by the query: ' || coalesce(\"s\", 'null')) AS VARCHAR) AS \"r\"",
            ],
            expected_types: &[DatabricksType::Null],
        },
        ConvertTestCase {
            description: "ASSERT_TRUE is NULL for a true condition and raises its message for a false or NULL one",
            query: "SELECT assert_true(x1 > 0, s) AS r FROM input",
            expected_sql: &[
                "THEN NULL ELSE error('raised by the query: ' || coalesce(\"s\", 'null')) END)",
            ],
            expected_types: &[DatabricksType::Null],
        },
        ConvertTestCase {
            description: "ARRAY_REPEAT rejects a count past the most elements an array holds",
            query: "SELECT array_repeat(s, x1) AS r FROM input",
            expected_sql: &["WHEN \"x1\" > 2147483632 THEN CAST(error('argument rejected: "],
            expected_types: &[DatabricksType::Array(Element::String)],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<DatabricksType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_a_raising_function_of_arguments_databricks_rejects_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "an IP function of a number, which Databricks rejects",
            query: "SELECT ip_version(x1) AS r FROM input",
            expected_reason: "IP_VERSION of (INT)",
        },
        RefuseTestCase {
            description: "ASSERT_TRUE of a condition that is no BOOLEAN, which Databricks rejects",
            query: "SELECT assert_true(x1) AS r FROM input",
            expected_reason: "ASSERT_TRUE of (INT)",
        },
    ];
    for test_case in test_cases {
        let reason = analyze(&format!("{FIXTURE}{}", test_case.query))
            .expect_err(test_case.description)
            .reason;
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}

//! Arrays and maps of DECIMAL values, which convert wherever no rule writes an element as text.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::models::DatabricksType;
use crate::databricks::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

const FIXTURE: &str =
    "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT)) AS input(ordinal, x1)) ";

#[test]
fn given_decimal_elements_when_no_rule_writes_them_as_text_then_they_convert() {
    let test_cases = [
        ConvertTestCase {
            description: "a map's DECIMAL value keeps its type",
            query: "SELECT map('k', CAST(x1 AS DECIMAL(10, 2)))['k'] AS r FROM input",
            expected_sql: &["DECIMAL(10, 2)"],
            expected_types: &[DatabricksType::Decimal {
                precision: 10,
                scale: 2,
            }],
        },
        ConvertTestCase {
            description: "SIZE of a DECIMAL array",
            query: "SELECT size(array(CAST(x1 AS DECIMAL(10, 2)))) AS r FROM input",
            expected_sql: &["DECIMAL(10, 2)"],
            expected_types: &[DatabricksType::Int],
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
fn given_decimal_elements_when_written_as_text_then_they_are_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "a DECIMAL array cast to STRING, which Java may write in scientific notation",
            query: "SELECT CAST(array(CAST(x1 AS DECIMAL(20, 10))) AS STRING) AS r FROM input",
            expected_reason: "to VARCHAR as Databricks does",
        },
        RefuseTestCase {
            description: "a DECIMAL array as a result column, whose text no recording shows",
            query: "SELECT array(CAST(x1 AS DECIMAL(10, 2))) AS r FROM input",
            expected_reason: "no rule writes the ARRAY<DECIMAL(10,2)> result column",
        },
        RefuseTestCase {
            description: "a map of DECIMAL values as a result column, whose text no recording shows",
            query: "SELECT map('k', CAST(x1 AS DECIMAL(10, 2))) AS r FROM input",
            expected_reason: "no rule writes the MAP<STRING, DECIMAL(10,2)> result column",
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

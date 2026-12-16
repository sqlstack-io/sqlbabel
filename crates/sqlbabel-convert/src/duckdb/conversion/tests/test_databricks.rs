//! DuckDB query semantics that need explicit Databricks spellings.

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

#[test]
fn given_a_typed_query_when_converting_then_databricks_preserves_types_and_nulls() {
    let test_cases = [
        ConvertTestCase {
            description: "negate null-safe equality for IS DISTINCT FROM",
            query: "SELECT 1 IS DISTINCT FROM CAST(NULL AS INT) AS different",
            expected_sql: "SELECT (NOT (CAST('1' AS INT) <=> CAST(NULL AS INT))) AS `different`",
        },
        ConvertTestCase {
            description: "filter an inline table and make DuckDB's null order explicit",
            query: "SELECT x FROM (VALUES (1), (2)) t(x) WHERE x >= 2 ORDER BY x DESC",
            expected_sql: "SELECT `x` AS `x` FROM VALUES (CAST('1' AS INT)), (CAST('2' AS INT)) AS `v` (`x`) WHERE (`x` >= CAST('2' AS INT)) ORDER BY `x` DESC NULLS LAST",
        },
        ConvertTestCase {
            description: "the negative endpoint must not pass through a positive signed integer",
            query: "SELECT -9223372036854775808 AS n",
            expected_sql: "SELECT CAST('-9223372036854775808' AS BIGINT) AS `n`",
        },
    ];
    for test_case in test_cases {
        let converted = analyze_databricks(test_case.query).expect("query converts");
        assert_eq!(
            converted.sql, test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_unproven_query_when_converting_then_databricks_refuses_it_whole() {
    let test_cases = [
        RefuseTestCase {
            description: "the conversion does not implement single precision",
            query: "SELECT CAST(NULL AS FLOAT) AS r",
            expected_reason: "no Databricks conversion for this DuckDB float cast",
        },
        RefuseTestCase {
            description: "the decimal limit belongs to the conversion rule",
            query: "SELECT 0.0000000001 AS r",
            expected_reason: "no exact Databricks conversion for numeric literal",
        },
        RefuseTestCase {
            description: "a large integer must not round silently in a comparison",
            query: "SELECT 9007199254740993 = CAST(9007199254740992 AS DOUBLE) AS r",
            expected_reason: "no shared comparison type",
        },
        RefuseTestCase {
            description: "a later row would widen the first row's type",
            query: "SELECT x FROM (VALUES (1), (2.1)) t(x)",
            expected_reason: "mixed VALUES types",
        },
        RefuseTestCase {
            description: "an unsupported clause cannot be dropped",
            query: "SELECT 1 AS r LIMIT 0",
            expected_reason: "limit",
        },
        RefuseTestCase {
            description: "an external table has no declared column types",
            query: "SELECT amount FROM orders",
            expected_reason: "orders is not defined",
        },
    ];
    for test_case in test_cases {
        let refused = analyze_databricks(test_case.query).expect_err("query refuses");
        assert!(
            refused.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refused.reason
        );
    }
}

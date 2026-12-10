use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::conversion::models::DuckdbOptions;
use crate::duckdb::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

/// A VARCHAR, a BIGINT and a DOUBLE column, as recorded cases write their input.
const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST('a' AS VARCHAR) AS g, CAST(3 AS BIGINT) AS x, CAST(1.5 AS DOUBLE) AS d) ";
/// The fixture as BigQuery SQL.
const BIGQUERY_FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, 'a' AS g, 3 AS x, 1.5 AS d) ";

#[test]
fn given_duckdb_case_and_in_when_converted_to_bigquery_then_each_comparison_holds_as_in_duckdb() {
    let test_cases = [
        ConvertTestCase {
            description: "a searched CASE keeps its branches",
            query: "SELECT CASE WHEN x > 0 THEN 'pos' WHEN x < 0 THEN 'neg' ELSE 'zero' END AS r FROM input",
            expected_sql: "SELECT CASE WHEN x > 0 THEN 'pos' WHEN x < 0 THEN 'neg' ELSE 'zero' END AS r FROM input",
        },
        ConvertTestCase {
            description: "a simple CASE over integers stays CASE x WHEN v",
            query: "SELECT CASE x WHEN 3 THEN 'three' WHEN 12 THEN 'twelve' END AS r FROM input",
            expected_sql: "SELECT CASE x WHEN 3 THEN 'three' WHEN 12 THEN 'twelve' END AS r FROM input",
        },
        ConvertTestCase {
            description: "a simple CASE over a DOUBLE that may be NaN compares as DuckDB, where NaN equals NaN",
            query: "SELECT CASE d WHEN d THEN 1 ELSE 0 END AS r FROM input",
            expected_sql: "SELECT CASE WHEN d = d OR IS_NAN(d) AND IS_NAN(d) THEN 1 ELSE 0 END AS r FROM input",
        },
        ConvertTestCase {
            description: "IN and NOT IN over plain comparisons stay IN, NULL in the list kept",
            query: "SELECT x IN (3, 12, NULL) AS r, g NOT IN ('a', 'b') AS s FROM input",
            expected_sql: "SELECT x IN (3, 12, NULL) AS r, g NOT IN ('a', 'b') AS s FROM input",
        },
        ConvertTestCase {
            description: "NOT IN over a DOUBLE that may be NaN becomes the negated OR of DuckDB's comparisons",
            query: "SELECT d NOT IN (d, 2.5) AS r FROM input",
            expected_sql: "SELECT NOT (d = d OR IS_NAN(d) AND IS_NAN(d) OR d = 2.5) AS r FROM input",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_case_or_in_duckdb_types_by_an_implicit_cast_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "CASE results of VARCHAR and BIGINT, which DuckDB casts to a common type",
            query: "SELECT CASE WHEN x > 0 THEN 'a' ELSE x END AS r FROM input",
            expected_reason: "common type",
        },
        RefuseTestCase {
            description: "a WHEN condition that is no BOOLEAN, which DuckDB casts first",
            query: "SELECT CASE WHEN x THEN 1 END AS r FROM input",
            expected_reason: "BOOLEAN",
        },
        RefuseTestCase {
            description: "IN comparing BIGINT with VARCHAR, which DuckDB casts one to the other",
            query: "SELECT x IN ('a') AS r FROM input",
            expected_reason: "by casting one to the other",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .map(|converted| converted.sql)
        .expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

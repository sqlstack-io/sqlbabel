use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::conversion::models::DuckdbOptions;
use crate::duckdb::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

/// Three rows in two groups of `g`, with a NULL `x` and `d`; `ordinal` is the only column of distinct values.
const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST('a' AS VARCHAR) AS g, CAST(3 AS BIGINT) AS x, CAST(1.5 AS DOUBLE) AS d UNION ALL SELECT 2, CAST('a' AS VARCHAR), CAST(NULL AS BIGINT), CAST(NULL AS DOUBLE) UNION ALL SELECT 3, CAST('b' AS VARCHAR), CAST(-7 AS BIGINT), CAST(0.5 AS DOUBLE)) ";
/// The fixture as BigQuery SQL.
const BIGQUERY_FIXTURE: &str = "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, 'a' AS g, 3 AS x, 1.5 AS d), STRUCT(2, 'a', CAST(NULL AS INT64), CAST(NULL AS FLOAT64)), STRUCT(3, 'b', -7, 0.5)])) ";

#[test]
fn given_duckdb_window_functions_when_converted_to_bigquery_then_they_read_the_same_rows() {
    let test_cases = [
        ConvertTestCase {
            description: "a negated sort operand reads the input, not its negated alias",
            query: "SELECT g, -input.x AS x FROM input ORDER BY -input.x",
            expected_sql: "SELECT g, -input.x AS x FROM input ORDER BY -input.x NULLS LAST",
        },
        ConvertTestCase {
            description: "an unshadowed sort operand needs no qualifier",
            query: "SELECT g, -input.x AS r FROM input ORDER BY -input.x",
            expected_sql: "SELECT g, -x AS r FROM input ORDER BY -x NULLS LAST",
        },
        ConvertTestCase {
            description: "a window in QUALIFY sorts on the input hidden by a result",
            query: "SELECT g, x AS ordinal FROM input AS t QUALIFY row_number() OVER (PARTITION BY g ORDER BY t.ordinal) = 1 ORDER BY g",
            expected_sql: "SELECT g, x AS ordinal FROM input AS t WHERE TRUE QUALIFY ROW_NUMBER() OVER (PARTITION BY g ORDER BY t.ordinal) = 1 ORDER BY g",
        },
        ConvertTestCase {
            description: "a window in QUALIFY keeps an ordinary input order",
            query: "SELECT g, x AS r FROM input AS t QUALIFY row_number() OVER (PARTITION BY g ORDER BY t.ordinal) = 1 ORDER BY g",
            expected_sql: "SELECT g, x AS r FROM input WHERE TRUE QUALIFY ROW_NUMBER() OVER (PARTITION BY g ORDER BY ordinal) = 1 ORDER BY g",
        },
        ConvertTestCase {
            description: "QUALIFY filters the input rather than the window result of the same name",
            query: "SELECT g, row_number() OVER (PARTITION BY g ORDER BY ordinal DESC) AS x FROM input QUALIFY input.x = 3 ORDER BY g",
            expected_sql: "SELECT g, ROW_NUMBER() OVER (PARTITION BY g ORDER BY ordinal DESC) AS x FROM input WHERE TRUE QUALIFY input.x = 3 ORDER BY g",
        },
        ConvertTestCase {
            description: "QUALIFY filters an unshadowed input beside a window result",
            query: "SELECT g, row_number() OVER (PARTITION BY g ORDER BY ordinal DESC) AS r FROM input QUALIFY input.x = 3 ORDER BY g",
            expected_sql: "SELECT g, ROW_NUMBER() OVER (PARTITION BY g ORDER BY ordinal DESC) AS r FROM input WHERE TRUE QUALIFY x = 3 ORDER BY g",
        },
        ConvertTestCase {
            description: "a RANGE offset over a key that may be NULL leaves NULLs where BigQuery sorts them, as no bounded frame reaches them",
            query: "SELECT max(x) OVER (ORDER BY x RANGE BETWEEN 5 PRECEDING AND 5 FOLLOWING) AS r FROM input",
            expected_sql: "SELECT MAX(x) OVER (ORDER BY x RANGE BETWEEN 5 PRECEDING AND 5 FOLLOWING) AS r FROM input",
        },
        ConvertTestCase {
            description: "row_number in an order without ties",
            query: "SELECT row_number() OVER (PARTITION BY g ORDER BY ordinal DESC) AS r FROM input",
            expected_sql: "SELECT ROW_NUMBER() OVER (PARTITION BY g ORDER BY ordinal DESC) AS r FROM input",
        },
        ConvertTestCase {
            description: "rank gives tied rows one value, so ties in its order are kept",
            query: "SELECT rank() OVER w AS r FROM input WINDOW w AS (ORDER BY x)",
            expected_sql: "SELECT RANK() OVER (ORDER BY x NULLS LAST) AS r FROM input",
        },
        ConvertTestCase {
            description: "lag with an offset and a default of the column's type",
            query: "SELECT lag(x, 2, 0) OVER (PARTITION BY g ORDER BY ordinal) AS r FROM input",
            expected_sql: "SELECT LAG(x, 2, 0) OVER (PARTITION BY g ORDER BY ordinal) AS r FROM input",
        },
        ConvertTestCase {
            description: "lag IGNORE NULLS reads the last non-NULL value before the row",
            query: "SELECT lag(x IGNORE NULLS) OVER (PARTITION BY g ORDER BY ordinal) AS r FROM input",
            expected_sql: "SELECT LAST_VALUE(x IGNORE NULLS) OVER (PARTITION BY g ORDER BY ordinal ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) AS r FROM input",
        },
        ConvertTestCase {
            description: "a ROWS frame from the current row excluding it starts one row after it",
            query: "SELECT min(x) OVER (ORDER BY ordinal ROWS BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING EXCLUDE CURRENT ROW) AS r FROM input",
            expected_sql: "SELECT MIN(x) OVER (ORDER BY ordinal ROWS BETWEEN 1 FOLLOWING AND UNBOUNDED FOLLOWING) AS r FROM input",
        },
        ConvertTestCase {
            description: "a ROWS frame to the current row excluding it ends one row before it, as does a frame with no end",
            query: "SELECT sum(x) OVER (ORDER BY ordinal ROWS BETWEEN 2 PRECEDING AND CURRENT ROW EXCLUDE CURRENT ROW) AS r, count(x) OVER (ORDER BY ordinal ROWS UNBOUNDED PRECEDING EXCLUDE CURRENT ROW) AS s FROM input",
            expected_sql: "SELECT SUM(x) OVER (ORDER BY ordinal ROWS BETWEEN 2 PRECEDING AND 1 PRECEDING) AS r, COUNT(x) OVER (ORDER BY ordinal ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) AS s FROM input",
        },
        ConvertTestCase {
            description: "a sum over a frame of rows in an order without ties",
            query: "SELECT sum(x) OVER (ORDER BY ordinal ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS r FROM input",
            expected_sql: "SELECT SUM(x) OVER (ORDER BY ordinal ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS r FROM input",
        },
        ConvertTestCase {
            description: "count(*) over a partition",
            query: "SELECT count(*) OVER (PARTITION BY g) AS r FROM input",
            expected_sql: "SELECT COUNT(*) OVER (PARTITION BY g) AS r FROM input",
        },
        ConvertTestCase {
            description: "QUALIFY with no WHERE, GROUP BY or HAVING, which BigQuery needs beside it",
            query: "SELECT g, x FROM input QUALIFY row_number() OVER (PARTITION BY g ORDER BY ordinal) = 1 ORDER BY g",
            expected_sql: "SELECT g, x FROM input WHERE TRUE QUALIFY ROW_NUMBER() OVER (PARTITION BY g ORDER BY ordinal) = 1 ORDER BY g",
        },
        ConvertTestCase {
            description: "ORDER BY ALL orders every output by position, NULLs last where one may be NULL",
            query: "SELECT g, x FROM input ORDER BY ALL",
            expected_sql: "SELECT g, x FROM input ORDER BY 1, 2 NULLS LAST",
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
fn given_a_window_whose_rows_could_differ_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "fill with tied ordering keys",
            query: "SELECT fill(x) OVER (ORDER BY g) AS r FROM input",
            expected_reason: "leaves ties",
        },
        RefuseTestCase {
            description: "row_number in an order with ties numbers tied rows in arrival order",
            query: "SELECT row_number() OVER (ORDER BY g) AS r FROM input",
            expected_reason: "leaves ties",
        },
        RefuseTestCase {
            description: "a frame counting rows with no ORDER BY counts them in arrival order",
            query: "SELECT sum(x) OVER (ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS r FROM input",
            expected_reason: "leaves ties",
        },
        RefuseTestCase {
            description: "a ROWS frame excluding the current row from its middle, which no shifted bound writes",
            query: "SELECT min(x) OVER (ORDER BY ordinal ROWS BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE CURRENT ROW) AS r FROM input",
            expected_reason: "no EXCLUDE",
        },
        RefuseTestCase {
            description: "a ROWS frame of only the current row and zero rows after it, excluding the current row",
            query: "SELECT min(x) OVER (ORDER BY ordinal ROWS BETWEEN CURRENT ROW AND 0 FOLLOWING EXCLUDE CURRENT ROW) AS r FROM input",
            expected_reason: "no EXCLUDE",
        },
        RefuseTestCase {
            description: "a RANGE frame excluding the current row, whose peers it keeps",
            query: "SELECT min(x) OVER (ORDER BY ordinal RANGE BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING EXCLUDE CURRENT ROW) AS r FROM input",
            expected_reason: "no EXCLUDE",
        },
        RefuseTestCase {
            description: "a frame excluding ties",
            query: "SELECT min(x) OVER (ORDER BY ordinal ROWS BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING EXCLUDE TIES) AS r FROM input",
            expected_reason: "no EXCLUDE",
        },
        RefuseTestCase {
            description: "a RANGE offset with an UNBOUNDED side over a key that may be NULL, whose NULLs BigQuery sorts first",
            query: "SELECT count(*) OVER (ORDER BY x RANGE BETWEEN UNBOUNDED PRECEDING AND 3 FOLLOWING) AS r FROM input",
            expected_reason: "UNBOUNDED side over a key that may be NULL",
        },
        RefuseTestCase {
            description: "a DOUBLE partition key, whose zeros DuckDB partitions together",
            query: "SELECT count(*) OVER (PARTITION BY d) AS r FROM input",
            expected_reason: "DOUBLE",
        },
        RefuseTestCase {
            description: "lag with a default read from a column",
            query: "SELECT lag(x, 1, x) OVER (ORDER BY ordinal) AS r FROM input",
            expected_reason: "known value",
        },
        RefuseTestCase {
            description: "a window function in WHERE",
            query: "SELECT x AS r FROM input WHERE row_number() OVER (ORDER BY ordinal) = 1",
            expected_reason: "select list, QUALIFY or ORDER BY",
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

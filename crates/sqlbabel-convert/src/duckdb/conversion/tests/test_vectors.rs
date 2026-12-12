use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::conversion::models::DuckdbOptions;
use crate::duckdb::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

/// Two DOUBLE lists, the second NULL in one row; two DOUBLE[3] arrays, the second NULL in one row; and an INTEGER list.
const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST([1.0, 2.0] AS DOUBLE[]) AS p, CAST([3.0, 4.0] AS DOUBLE[]) AS q, CAST([1.0, 2.0, 3.0] AS DOUBLE[3]) AS a, CAST([2.0, 0.0, 1.0] AS DOUBLE[3]) AS b, CAST([1, 2] AS INTEGER[]) AS k UNION ALL SELECT 2, CAST([0.5] AS DOUBLE[]), CAST(NULL AS DOUBLE[]), CAST([0.0, 0.0, 0.0] AS DOUBLE[3]), CAST(NULL AS DOUBLE[3]), CAST([3] AS INTEGER[])) ";
/// The fixture as BigQuery SQL.
const BIGQUERY_FIXTURE: &str = "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, [1.0, 2.0] AS p, [3.0, 4.0] AS q, [1.0, 2.0, 3.0] AS a, [2.0, 0.0, 1.0] AS b, [1, 2] AS k), STRUCT(2, [0.5], CAST(NULL AS ARRAY<FLOAT64>), [0.0, 0.0, 0.0], CAST(NULL AS ARRAY<FLOAT64>), [3])])) ";
/// The raise where an element is NULL.
const NULL_ELEMENT: &str =
    "ERROR('Invalid Input Error: a vector function argument can not contain NULL values')";
/// The raise where two lists differ in length.
const DIMENSIONS: &str = "ERROR('Invalid Input Error: list dimensions must be equal')";
/// The raise where a sum might not be exact.
const SUM_ORDER: &str = "ERROR('float_sum_order: BigQuery computes this vector function as DuckDB does only where every element is a whole multiple of 2^-16 and each sum of squares or products stays below 2^20')";
/// The check that every element of both vectors is a whole multiple of 2^-16.
const SCALED: &str = "COUNTIF(x * 65536 <> TRUNC(x * 65536) OR y * 65536 <> TRUNC(y * 65536)) = 0";

#[test]
fn given_duckdb_vector_functions_when_converted_then_they_raise_and_compute_as_duckdb_does() {
    let paired = "FROM UNNEST(p) AS x WITH OFFSET AS i, UNNEST([q[OFFSET(i)]]) AS y";
    let inner = format!(
        "SELECT CASE WHEN EXISTS(SELECT 1 FROM UNNEST(p) AS v WHERE v IS NULL) OR EXISTS(SELECT 1 FROM UNNEST(q) AS v WHERE v IS NULL) THEN {NULL_ELEMENT} WHEN q IS NULL THEN NULL WHEN ARRAY_LENGTH(p) <> ARRAY_LENGTH(q) THEN {DIMENSIONS} ELSE (SELECT IF({SCALED} AND IFNULL(SUM(ABS(x * y)), 0) < 1048576, IFNULL(SUM(x * y), 0), {SUM_ORDER}) {paired}) END AS r FROM input"
    );
    let distance = format!(
        "SELECT CASE WHEN b IS NULL THEN NULL WHEN EXISTS(SELECT 1 FROM UNNEST(a) AS v WHERE v IS NULL) OR EXISTS(SELECT 1 FROM UNNEST(b) AS v WHERE v IS NULL) THEN {NULL_ELEMENT} ELSE (SELECT IF({SCALED} AND IFNULL(SUM((x - y) * (x - y)), 0) < 1048576, SQRT(IFNULL(SUM((x - y) * (x - y)), 0)), {SUM_ORDER}) FROM UNNEST(a) AS x WITH OFFSET AS i, UNNEST([b[OFFSET(i)]]) AS y) END AS r FROM input"
    );
    let cosine = format!(
        "SELECT CASE WHEN EXISTS(SELECT 1 FROM UNNEST(p) AS v WHERE v IS NULL) OR EXISTS(SELECT 1 FROM UNNEST(q) AS v WHERE v IS NULL) THEN {NULL_ELEMENT} WHEN q IS NULL THEN NULL WHEN ARRAY_LENGTH(p) <> ARRAY_LENGTH(q) THEN {DIMENSIONS} WHEN ARRAY_LENGTH(p) = 0 THEN NULL ELSE (SELECT IF({SCALED} AND IFNULL(SUM(x * x), 0) < 1048576 AND IFNULL(SUM(y * y), 0) < 1048576, 1 - IF(SUM(x * x) * SUM(y * y) = 0, CAST('nan' AS FLOAT64), LEAST(GREATEST(SUM(x * y) / SQRT(SUM(x * x) * SUM(y * y)), -1), 1)), {SUM_ORDER}) {paired}) END AS r FROM input"
    );
    let literal = format!(
        "SELECT CASE WHEN EXISTS(SELECT 1 FROM UNNEST(p) AS v WHERE v IS NULL) THEN {NULL_ELEMENT} WHEN ARRAY_LENGTH(p) <> 2 THEN {DIMENSIONS} ELSE (SELECT IF(COUNTIF(x * 65536 <> TRUNC(x * 65536)) = 0 AND IFNULL(SUM(ABS(x * y)), 0) < 1048576, -IFNULL(SUM(x * y), 0), {SUM_ORDER}) FROM UNNEST(p) AS x WITH OFFSET AS i, UNNEST([[1.0, 0.5][OFFSET(i)]]) AS y) END AS r FROM input"
    );
    let cross = format!(
        "SELECT IFNULL(CASE WHEN b IS NULL THEN NULL WHEN EXISTS(SELECT 1 FROM UNNEST(ARRAY_CONCAT(a, b)) AS e WHERE e IS NULL) THEN {NULL_ELEMENT} WHEN EXISTS(SELECT 1 FROM UNNEST(ARRAY_CONCAT(a, b)) AS e WHERE e * 65536 <> TRUNC(e * 65536) OR NOT ABS(e) < 1024) THEN {SUM_ORDER} ELSE [a[OFFSET(1)] * b[OFFSET(2)] - a[OFFSET(2)] * b[OFFSET(1)], a[OFFSET(2)] * b[OFFSET(0)] - a[OFFSET(0)] * b[OFFSET(2)], a[OFFSET(0)] * b[OFFSET(1)] - a[OFFSET(1)] * b[OFFSET(0)]] END, ERROR('BigQuery returns a NULL array as an empty one, so a NULL list cannot be returned')) AS r FROM input"
    );
    let test_cases = [
        ConvertTestCase {
            description: "a list function raises on a NULL element before it reads a NULL list, then on lengths that differ",
            query: "SELECT list_inner_product(p, q) AS r FROM input",
            expected_sql: inner.leak(),
        },
        ConvertTestCase {
            description: "an array function reads a NULL array before a NULL element, and arrays of one size need no length check",
            query: "SELECT array_distance(a, b) AS r FROM input",
            expected_sql: distance.leak(),
        },
        ConvertTestCase {
            description: "<=> is list_cosine_distance: NULL for empty lists, NaN for a zero vector, clamped to [-1, 1]",
            query: "SELECT p <=> q AS r FROM input",
            expected_sql: cosine.leak(),
        },
        ConvertTestCase {
            description: "a constant argument needs neither its NULL check nor its scale check",
            query: "SELECT list_negative_dot_product(p, [1.0, 0.5]::DOUBLE[]) AS r FROM input",
            expected_sql: literal.leak(),
        },
        ConvertTestCase {
            description: "two constant vectors fold: a zero vector's cosine is NaN, a negated empty sum -0.0, a distance exact",
            query: "SELECT array_cosine_similarity([1.0, 2.0, 3.0]::DOUBLE[3], [0.0, 0.0, 0.0]::DOUBLE[3]) AS r, list_negative_inner_product([1.0]::DOUBLE[], [0.0]::DOUBLE[]) AS s, [0.0, 0.0]::DOUBLE[] <-> [3.0, 4.0]::DOUBLE[] AS t FROM input",
            expected_sql: "SELECT CAST('nan' AS FLOAT64) AS r, CAST('-0' AS FLOAT64) AS s, 5.0 AS t FROM input",
        },
        ConvertTestCase {
            description: "a constant list holding NULL raises, as DuckDB checks elements first",
            query: "SELECT list_distance(p, [1.0, NULL]::DOUBLE[]) AS r FROM input",
            expected_sql: format!("SELECT {NULL_ELEMENT} AS r FROM input").leak(),
        },
        ConvertTestCase {
            description: "array_cross_product computes DuckDB's three differences where each element is small and exact",
            query: "SELECT array_cross_product(a, b) AS r FROM input",
            expected_sql: cross.leak(),
        },
        ConvertTestCase {
            description: "a list cast to an array raises where its length is not the array's size",
            query: "SELECT CAST(p AS DOUBLE[2]) AS r FROM input",
            expected_sql: "SELECT IF(ARRAY_LENGTH(p) <> 2, ERROR('Conversion Error: Cannot cast list with length other than the array size'), p) AS r FROM input",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: refused: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdb_vector_functions_no_rule_proves_when_converted_then_they_are_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "integer elements, which DuckDB reads as DOUBLE",
            query: "SELECT list_distance(k, k) AS r FROM input",
            expected_reason: "INTEGER elements",
        },
        RefuseTestCase {
            description: "an array function given lists",
            query: "SELECT array_inner_product(p, q) AS r FROM input",
            expected_reason: "two arrays of one size",
        },
        RefuseTestCase {
            description: "a constant list cast to an array of another size, on which DuckDB raises",
            query: "SELECT CAST([1.0, 2.0] AS DOUBLE[3]) AS r FROM input",
            expected_reason: "DuckDB raises casting a list of 2 elements",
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

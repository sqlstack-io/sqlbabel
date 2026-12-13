use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::conversion::models::DuckdbOptions;
use crate::duckdb::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

/// A STRUCT column NULL in the second row, a BIGINT and a VARCHAR NULL in the second row.
const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST({'a': 1, 'b': 'x'} AS STRUCT(a INTEGER, b VARCHAR)) AS s, CAST(5 AS BIGINT) AS x, CAST('x' AS VARCHAR) AS y UNION ALL SELECT 2, CAST(NULL AS STRUCT(a INTEGER, b VARCHAR)), CAST(6 AS BIGINT), CAST(NULL AS VARCHAR)) ";
/// The fixture as BigQuery SQL.
const BIGQUERY_FIXTURE: &str = "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, STRUCT(1 AS a, 'x' AS b) AS s, 5 AS x, 'x' AS y), STRUCT(2, CAST(NULL AS STRUCT<a INT64, b STRING>), 6, CAST(NULL AS STRING))])) ";

#[test]
fn given_duckdb_structs_when_converted_then_they_read_and_build_as_duckdb_does() {
    let test_cases = [
        ConvertTestCase {
            description: "a field read by dot or by subscript finds the field without case, and is NULL of a NULL struct as in BigQuery",
            query: "SELECT s.a AS r, s['B'] AS t FROM input",
            expected_sql: "SELECT s.a AS r, s.b AS t FROM input",
        },
        ConvertTestCase {
            description: "row is unnamed, so it is not STRUCT(x, y), which BigQuery names after the columns",
            query: "SELECT row(x, y) AS r, row(x) AS t FROM input",
            expected_sql: "SELECT (x, y) AS r, STRUCT<INT64>(x) AS t FROM input",
        },
        ConvertTestCase {
            description: "struct_insert of a NULL struct keeps its fields as NULLs, as DuckDB does",
            query: "SELECT struct_insert(s, c := 2.5) AS r FROM input",
            expected_sql: "SELECT STRUCT(s.a AS a, s.b AS b, NUMERIC '2.5' AS c) AS r FROM input",
        },
        ConvertTestCase {
            description: "struct_update renames the field it replaces to the name written",
            query: "SELECT struct_update(s, B := 'z') AS r FROM input",
            expected_sql: "SELECT STRUCT(s.a AS a, 'z' AS B) AS r FROM input",
        },
        ConvertTestCase {
            description: "struct_values of a NULL struct is NULL",
            query: "SELECT struct_values(s) AS r FROM input",
            expected_sql: "SELECT IF(s IS NULL, NULL, (s.a, s.b)) AS r FROM input",
        },
        ConvertTestCase {
            description: "struct_contains and struct_position compare text with the text fields only, a NULL field matching nothing",
            query: "SELECT struct_contains(row(x, y), 'x') AS r, struct_position(row(y, x, y), 'x') AS t FROM input",
            expected_sql: "SELECT IFNULL(y = 'x', FALSE) AS r, CASE WHEN y = 'x' THEN 1 WHEN y = 'x' THEN 3 END AS t FROM input",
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
fn given_duckdb_structs_duckdb_rejects_when_converted_then_they_are_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "a named struct read by position, on which DuckDB's binder raises",
            query: "SELECT s[1] AS r FROM input",
            expected_reason: "known name or position",
        },
        RefuseTestCase {
            description: "struct_insert of a field the struct has under another case",
            query: "SELECT struct_insert(s, A := 1) AS r FROM input",
            expected_reason: "DuckDB raises on struct_insert of the field `A`",
        },
        RefuseTestCase {
            description: "a struct literal naming a field twice under another case",
            query: "SELECT {'a': 1, 'A': 2} AS r FROM input",
            expected_reason: "named twice",
        },
        RefuseTestCase {
            description: "struct_contains of a named struct, which DuckDB's binder rejects",
            query: "SELECT struct_contains(s, 'x') AS r FROM input",
            expected_reason: "TUPLE of text and numbers",
        },
        RefuseTestCase {
            description: "a cast that reorders fields by name",
            query: "SELECT CAST(s AS STRUCT(b VARCHAR, a INTEGER)) AS r FROM input",
            expected_reason: "other field names",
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

#[test]
fn given_struct_comparisons_when_converted_then_they_are_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "= of two structs, which DuckDB answers TRUE where both have a NULL field",
            query: "SELECT s = s AS r FROM input",
            expected_reason: "no rule compares them",
        },
        RefuseTestCase {
            description: "<> of known structs with a NULL field",
            query: "SELECT {'a': 1} <> {'a': NULL} AS r FROM input",
            expected_reason: "no rule compares them",
        },
        RefuseTestCase {
            description: "nullif of structs, which DuckDB answers NULL where both have a NULL field",
            query: "SELECT nullif(s, s) AS r FROM input",
            expected_reason: "no rule compares STRUCTs",
        },
        RefuseTestCase {
            description: "list_contains of a struct, whose list of structs would read as a list of NULLs",
            query: "SELECT list_contains([s], s) AS r FROM input",
            expected_reason: "no rule converts a list of STRUCT elements",
        },
        RefuseTestCase {
            description: "list_contains of a list of NULLs and a struct",
            query: "SELECT list_contains([NULL], s) AS r FROM input",
            expected_reason: "no rule compares STRUCTs",
        },
        RefuseTestCase {
            description: "list_has_any of struct lists",
            query: "SELECT list_has_any([s], [s]) AS r FROM input",
            expected_reason: "no rule converts a list of STRUCT elements",
        },
        RefuseTestCase {
            description: "list_unique of structs, which BigQuery cannot count as distinct",
            query: "SELECT list_unique([s]) AS r FROM input",
            expected_reason: "no rule converts a list of STRUCT elements",
        },
        RefuseTestCase {
            description: "greatest of structs, which BigQuery cannot order",
            query: "SELECT greatest(s, s) AS r FROM input",
            expected_reason: "no rule compares them",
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

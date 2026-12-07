//! Converting BigQuery statements: what each rule writes and what it refuses.

use crate::bigquery::analysis::main::analyze::analyze;

const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST(-7 AS INT64) AS x1, CAST(2.5 AS FLOAT64) AS f \
     UNION ALL SELECT 2, CAST(NULL AS INT64), CAST('NaN' AS FLOAT64)) ";

struct ConvertTestCase {
    description: &'static str,
    query: &'static str,
    expected_select: &'static str,
}

struct RefuseTestCase {
    description: &'static str,
    query: &'static str,
    expected_reason: &'static str,
}

#[test]
fn given_a_query_over_the_fixture_when_converted_then_duckdb_sql_computes_as_bigquery_does() {
    let test_cases = [
        ConvertTestCase {
            description: "the fixture becomes VALUES typed by its first row, and the query reads it",
            query: "SELECT x1 AS r FROM input ORDER BY ordinal",
            expected_select: "WITH \"input\"(\"ordinal\", \"x1\", \"f\") AS (VALUES (CAST(1 AS BIGINT), CAST(-7 AS BIGINT), CAST(2.5 AS DOUBLE)), (2, CAST(NULL AS BIGINT), CAST('NaN' AS DOUBLE))) SELECT \"x1\" AS \"r\" FROM \"input\" ORDER BY \"ordinal\"",
        },
        ConvertTestCase {
            description: "^ is XOR, which DuckDB spells xor",
            query: "SELECT x1 ^ 3 AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT xor(\"x1\", 3) AS \"r\"",
        },
        ConvertTestCase {
            description: "a hexadecimal literal folds to its value",
            query: "SELECT 0x1F AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(31 AS BIGINT) AS \"r\"",
        },
        ConvertTestCase {
            description: ">> by a literal shifts the 64-bit word, filling with zeros",
            query: "SELECT x1 >> 1 AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT ((\"x1\" >> 1) & 9223372036854775807) AS \"r\"",
        },
        ConvertTestCase {
            description: "GREATEST is NULL when any argument is NULL",
            query: "SELECT GREATEST(x1, 2) AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (CASE WHEN \"x1\" IS NULL THEN NULL ELSE greatest(\"x1\", CAST(2 AS BIGINT)) END) AS \"r\"",
        },
        ConvertTestCase {
            description: "a FLOAT64 equality reads NaN as equal to nothing",
            query: "SELECT f = f AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT (CASE WHEN isnan(\"f\") THEN FALSE ELSE (\"f\" = \"f\") END) AS \"r\"",
        },
        ConvertTestCase {
            description: "a literal division by zero folds to BigQuery's error",
            query: "SELECT 1 / 0 AS r FROM input ORDER BY ordinal",
            expected_select: "SELECT CAST(error('Division by zero') AS DOUBLE) AS \"r\"",
        },
    ];
    for test_case in test_cases {
        let sql = format!("{FIXTURE}{}", test_case.query);
        let converted = analyze(&sql).unwrap_or_else(|refusal| {
            panic!("{}: refused: {}", test_case.description, refusal.reason)
        });
        assert!(
            converted.sql.contains(test_case.expected_select),
            "{}: {}",
            test_case.description,
            converted.sql
        );
    }
}

#[test]
fn given_a_form_no_rule_proves_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "NUMERIC math is computed in decimal by BigQuery",
            query: "SELECT EXP(CAST(1 AS NUMERIC)) AS r FROM input ORDER BY ordinal",
            expected_reason: "NUMERIC in decimal",
        },
        RefuseTestCase {
            description: "cbrt differs by 1 ULP",
            query: "SELECT CBRT(f) AS r FROM input ORDER BY ordinal",
            expected_reason: "1 ULP",
        },
    ];
    for test_case in test_cases {
        let sql = format!("{FIXTURE}{}", test_case.query);
        match analyze(&sql) {
            Ok(converted) => panic!("{}: converted: {}", test_case.description, converted.sql),
            Err(refusal) => assert!(
                refusal.reason.contains(test_case.expected_reason),
                "{}: {}",
                test_case.description,
                refusal.reason
            ),
        }
    }
}

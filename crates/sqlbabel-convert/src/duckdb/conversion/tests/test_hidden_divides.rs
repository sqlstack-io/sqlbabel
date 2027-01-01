//! A whole-number divide by zero beside a NULL, which DuckDB raises and the target could miss.

use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::models::DuckdbOptions;
use crate::duckdb::conversion::tests::test_types::ReliedTestCase;

const FIXTURE: &str =
    "WITH t AS (SELECT CAST(1 AS BIGINT) AS n, CAST(7 AS BIGINT) AS a, CAST(2 AS BIGINT) AS b) ";

#[test]
fn given_a_divide_beside_a_value_when_converted_to_bigquery_then_a_zero_still_raises() {
    let test_cases = [
        ReliedTestCase {
            description: "a row out of an array holds both operands",
            query: "SELECT n - (a // b) AS r FROM t",
            expected_sql: "SELECT (SELECT o0 - o1 FROM UNNEST([STRUCT(n AS o0, DIV(a, b) AS o1)])) AS r",
            expected_divergences: &[],
        },
        ReliedTestCase {
            description: "a comparison in WHERE, where GROUP BY does not reach",
            query: "SELECT n FROM t WHERE n < (a % b) GROUP BY n",
            expected_sql: "WHERE (SELECT o0 < o1 FROM UNNEST([STRUCT(n AS o0, MOD(a, b) AS o1)]))",
            expected_divergences: &[],
        },
        ReliedTestCase {
            description: "a literal is never NULL",
            query: "SELECT (a // b) + 1 AS r FROM t",
            expected_sql: "SELECT (DIV(a, b)) + 1 AS r",
            expected_divergences: &[],
        },
        ReliedTestCase {
            description: "a literal divisor other than 0 cannot fail",
            query: "SELECT n - (a // 2) AS r FROM t",
            expected_sql: "SELECT n - (DIV(a, 2)) AS r",
            expected_divergences: &[],
        },
        ReliedTestCase {
            description: "a grouped select list takes no sub-select",
            query: "SELECT n, n + (a // b) AS r FROM t GROUP BY n, a, b",
            expected_sql: "n + (DIV(a, b)) AS r",
            expected_divergences: &["unnoticed_zero_division"],
        },
        ReliedTestCase {
            description: "the SQL written for a PostgreSQL operation reads as the plain operation",
            query: "SELECT list_transform([{'o0': n, 'o1': (a // b)}], lambda pg_held: (struct_extract(pg_held, 'o0') - struct_extract(pg_held, 'o1')))[1] AS r FROM t",
            expected_sql: "SELECT (SELECT o0 - o1 FROM UNNEST([STRUCT(n AS o0, DIV(a, b) AS o1)])) AS r",
            expected_divergences: &[],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: refused: {}", test_case.description, refusal.reason));
        assert!(
            converted.sql.contains(test_case.expected_sql),
            "{}: {}",
            test_case.description,
            converted.sql
        );
        let relied: Vec<&str> = converted
            .provenance
            .divergences
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            relied, test_case.expected_divergences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_divide_beside_a_value_when_converted_to_databricks_then_a_zero_still_raises() {
    let test_cases = [
        ReliedTestCase {
            description: "a struct holds both operands",
            query: "SELECT n - (a // b) AS r FROM t",
            expected_sql: "TRANSFORM(ARRAY(STRUCT(`n` AS `o0`, CAST((`a` DIV `b`) AS BIGINT) AS `o1`)), held -> (`held`.`o0` - `held`.`o1`))[0] AS `r`",
            expected_divergences: &[],
        },
        ReliedTestCase {
            description: "a literal is never NULL",
            query: "SELECT (a // b) + 1 AS r FROM t",
            expected_sql: "SELECT (CAST((`a` DIV `b`) AS BIGINT) + CAST('1' AS INT)) AS `r`",
            expected_divergences: &[],
        },
    ];
    for test_case in test_cases {
        let converted = analyze_databricks(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| {
                panic!("{}: refused: {}", test_case.description, refusal.reason)
            });
        assert!(
            converted.sql.contains(test_case.expected_sql),
            "{}: {}",
            test_case.description,
            converted.sql
        );
        let relied: Vec<&str> = converted
            .provenance
            .divergences
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            relied, test_case.expected_divergences,
            "{}",
            test_case.description
        );
    }
}

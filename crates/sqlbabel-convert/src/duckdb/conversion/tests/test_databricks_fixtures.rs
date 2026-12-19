//! Databricks conversion of positional DuckDB rows.

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

#[test]
fn given_positional_rows_when_converting_then_preserve_names_and_decimal_types() {
    let test_cases = [
        ConvertTestCase {
            description: "qualified grouping keys bind to the visible alias",
            query: "WITH t AS (SELECT 'a' AS g, 1 AS i UNION ALL SELECT 'a', 2) SELECT p.g AS g, max(p.i) AS r FROM t AS p GROUP BY p.g",
            expected_sql: "WITH `t` AS (SELECT 'a' AS `g`, CAST('1' AS INT) AS `i` UNION ALL SELECT 'a' AS `g`, CAST('2' AS INT) AS `i`) SELECT `p`.`g` AS `g`, MAX(`p`.`i`) AS `r` FROM `t` AS `p` GROUP BY `g`",
        },
        ConvertTestCase {
            description: "an exact timestamp comparison retains the last microsecond before the epoch",
            query: "WITH t AS (SELECT CAST('1969-12-31 23:59:59.999999' AS TIMESTAMP_NS) AS d) SELECT t.d < CAST('1970-01-01' AS TIMESTAMP_NS) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(TIMESTAMP_MICROS(-1) AS TIMESTAMP_NTZ) AS `d`) SELECT (`t`.`d` < CAST(TIMESTAMP_MICROS(0) AS TIMESTAMP_NTZ)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "positional union rows inherit the first row's names",
            query: "WITH t AS (SELECT 1 AS i, 'x' AS s UNION ALL SELECT 2, 'y' UNION ALL SELECT 3, 'z') SELECT t.s AS r FROM t ORDER BY t.i NULLS LAST",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `i`, 'x' AS `s` UNION ALL SELECT CAST('2' AS INT) AS `i`, 'y' AS `s` UNION ALL SELECT CAST('3' AS INT) AS `i`, 'z' AS `s`) SELECT `t`.`s` AS `r` FROM `t` ORDER BY `t`.`i` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "a decimal replacement applies to the named column in every branch",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(2,0)) AS i) FROM (SELECT 'x' AS s, 7 AS i UNION ALL SELECT 'y', 12)) SELECT i FROM t",
            expected_sql: "WITH `t` AS (SELECT 'x' AS `s`, CAST(CAST('7' AS INT) AS DECIMAL(2,0)) AS `i` UNION ALL SELECT 'y' AS `s`, CAST(CAST('12' AS INT) AS DECIMAL(2,0)) AS `i`) SELECT `i` AS `i` FROM `t`",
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
fn given_incompatible_rows_when_converting_then_refuse_the_union() {
    let test_cases = [
        RefuseTestCase {
            description: "a table alias hides the original name",
            query: "WITH t AS (SELECT 1 AS i) SELECT max(t.i) AS r FROM t AS p",
            expected_reason: "no input named t",
        },
        RefuseTestCase {
            description: "one nanosecond must not round to zero in a comparison",
            query: "WITH t AS (SELECT CAST('1970-01-01 00:00:00.000000001' AS TIMESTAMP_NS) AS d) SELECT t.d = CAST('1970-01-01' AS TIMESTAMP_NS) AS r FROM t",
            expected_reason: "custom cast",
        },
        RefuseTestCase {
            description: "promoting an ordinary timestamp to nanoseconds can overflow",
            query: "WITH t AS (SELECT '1970-01-01'::TIMESTAMP_NS AS d) SELECT d < '2400-01-01'::TIMESTAMP AS r FROM t",
            expected_reason: "custom cast",
        },
        RefuseTestCase {
            description: "a typed timestamp literal can also overflow during promotion",
            query: "WITH t AS (SELECT '1970-01-01'::TIMESTAMP_NS AS d) SELECT TIMESTAMP '1500-01-01' < d AS r FROM t",
            expected_reason: "custom cast",
        },
        RefuseTestCase {
            description: "a timestamp outside the signed nanosecond range must still fail",
            query: "WITH t AS (SELECT CAST('2400-01-01' AS TIMESTAMP_NS) AS d) SELECT t.d IS NULL AS r FROM t",
            expected_reason: "custom cast",
        },
        RefuseTestCase {
            description: "a later row cannot change the type of a positional column",
            query: "WITH t AS (SELECT 1 AS i UNION ALL SELECT '2') SELECT i FROM t",
            expected_reason: "equal column types",
        },
        RefuseTestCase {
            description: "an ordinal that overflows the replacement cannot be rounded or omitted",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i UNION ALL SELECT 10)) SELECT i FROM t",
            expected_reason: "decimal",
        },
        RefuseTestCase {
            description: "the cast cannot move below a fractional union",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(2,0)) AS i) FROM (SELECT 1 AS i UNION ALL SELECT 1.5)) SELECT i FROM t",
            expected_reason: "integer literals",
        },
        RefuseTestCase {
            description: "normalising a replacement must not drop a filter",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(2,0)) AS i) FROM (SELECT 1 AS i UNION ALL SELECT 2) WHERE i > 1) SELECT i FROM t",
            expected_reason: "where_clause",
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

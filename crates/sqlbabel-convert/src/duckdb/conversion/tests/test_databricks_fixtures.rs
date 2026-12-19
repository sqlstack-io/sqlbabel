//! Databricks conversion of positional DuckDB rows.

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

#[test]
fn given_positional_rows_when_converting_then_preserve_names_and_decimal_types() {
    let test_cases = [
        ConvertTestCase {
            description: "a time formatted through a nanosecond epoch retains all six fractional digits",
            query: "WITH t AS (SELECT CAST('12:34:56.123456' AS TIME_NS) AS v) SELECT strftime(make_timestamp_ns(epoch_ns(t.v)), '%H:%M:%S.%f') AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT 45296123456L AS `v`) SELECT DATE_FORMAT(TIMESTAMP_MICROS(`t`.`v`), 'HH:mm:ss.SSSSSS') AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "count skips nulls and the unique decimal key bounds its result",
            query: "WITH t AS (SELECT CAST(1 AS DECIMAL(1,0)) AS i, 'a' AS s UNION ALL SELECT CAST(2 AS DECIMAL(1,0)), NULL::VARCHAR) SELECT CAST(count(t.s) OVER (ORDER BY t.i NULLS LAST ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS DECIMAL(2,0)) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `i`, 'a' AS `s` UNION ALL SELECT CAST(CAST('2' AS INT) AS DECIMAL(1,0)) AS `i`, CAST(NULL AS STRING) AS `s`) SELECT CAST(COUNT(`s`) OVER (ORDER BY `i` ASC NULLS LAST ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS DECIMAL(2,0)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "an explicit decimal holds all 38 digits without a floating point intermediate",
            query: "SELECT CAST(-99999999999999999999999999999999999999 AS DECIMAL(38,0)) AS a, CAST(0.1234567891 AS DECIMAL(38,10)) AS b",
            expected_sql: "SELECT CAST('-99999999999999999999999999999999999999' AS DECIMAL(38,0)) AS `a`, CAST('0.1234567891' AS DECIMAL(38,10)) AS `b`",
        },
        ConvertTestCase {
            description: "the UTC session supplies the missing offset without overriding explicit offsets",
            query: "SELECT CAST('1969-12-31 23:59:59.999999' AS TIMESTAMPTZ) AS a, CAST('1970-01-01 01:00:00+01:00' AS TIMESTAMPTZ) AS b",
            expected_sql: "SELECT TIMESTAMP_MICROS(-1) AS `a`, TIMESTAMP_MICROS(0) AS `b`",
        },
        ConvertTestCase {
            description: "a closed column of small decimal integers converts exactly to double",
            query: "WITH t AS (SELECT CAST(12 AS DECIMAL(38,0)) AS i) SELECT CAST(t.i AS DOUBLE) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('12' AS INT) AS DECIMAL(38,0)) AS `i`) SELECT CAST(`t`.`i` AS DOUBLE) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a unique decimal ordinal orders lag with a row-dependent default",
            query: "WITH t AS (SELECT CAST(2 AS DECIMAL(2,0)) AS i, 'a' AS s, 'x' AS d UNION ALL SELECT CAST(1 AS DECIMAL(2,0)), 'b', 'y') SELECT lag(t.s, 1, CAST(t.d AS VARCHAR)) OVER (ORDER BY t.i NULLS LAST) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('2' AS INT) AS DECIMAL(2,0)) AS `i`, 'a' AS `s`, 'x' AS `d` UNION ALL SELECT CAST(CAST('1' AS INT) AS DECIMAL(2,0)) AS `i`, 'b' AS `s`, 'y' AS `d`) SELECT LAG(`t`.`s`, 1, CAST(`t`.`d` AS STRING)) OVER (ORDER BY `i` ASC NULLS LAST) AS `r` FROM `t`",
        },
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
            description: "a repeated key gives no bound for a narrow count",
            query: "WITH t AS (SELECT CAST(1 AS DECIMAL(1,0)) AS i UNION ALL SELECT CAST(1 AS DECIMAL(1,0))) SELECT CAST(count(*) OVER () AS DECIMAL(2,0)) AS r FROM t",
            expected_reason: "decimal range",
        },
        RefuseTestCase {
            description: "a wide integer cannot overflow the declared decimal",
            query: "SELECT CAST(99999999999999999999999999999999999999 AS DECIMAL(37,0)) AS r",
            expected_reason: "numeric literal",
        },
        RefuseTestCase {
            description: "even one large decimal invalidates an exact double cast",
            query: "WITH t AS (SELECT CAST(12 AS DECIMAL(38,0)) AS i UNION ALL SELECT CAST(9007199254740993 AS DECIMAL(38,0))) SELECT CAST(t.i AS DOUBLE) AS r FROM t",
            expected_reason: "to Double",
        },
        RefuseTestCase {
            description: "a repeated decimal key leaves lag ambiguous",
            query: "WITH t AS (SELECT CAST(1 AS DECIMAL(2,0)) AS i, 'a' AS s UNION ALL SELECT CAST(1 AS DECIMAL(2,0)), 'b') SELECT lag(t.s) OVER (ORDER BY t.i) AS r FROM t",
            expected_reason: "ties",
        },
        RefuseTestCase {
            description: "a nullable decimal key does not prove a total order",
            query: "WITH t AS (SELECT CAST(NULL AS DECIMAL(2,0)) AS i, 'a' AS s UNION ALL SELECT CAST(NULL AS DECIMAL(2,0)), 'b') SELECT lead(t.s) OVER (ORDER BY t.i) AS r FROM t",
            expected_reason: "ties",
        },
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

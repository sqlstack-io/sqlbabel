//! Typed closed queries keep column names, cardinality and a deterministic LIMIT.

use crate::duckdb::analysis::main::analyze_clickhouse::analyze_clickhouse;
use crate::duckdb::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

#[test]
fn given_nullable_rows_when_counting_then_distinguish_rows_and_values() {
    let test_cases = [
        ConvertTestCase {
            description: "a negative list index counts from the end",
            query: "WITH t(i,x,n) AS (VALUES (1,[1,2,3],-1),(2,[NULL,5],4)) SELECT x[n] AS r FROM t ORDER BY i",
            expected_sql: "CAST(arrayElement(`src`.`x`, `src`.`n`) AS Nullable(Int32))",
        },
        ConvertTestCase {
            description: "a left join preserves every matching right row",
            query: "WITH t(i,x) AS (VALUES (1,2),(2,2),(3,NULL)) SELECT a.i AS l,b.i AS r FROM t a LEFT JOIN t b ON a.x=b.x ORDER BY ALL",
            expected_sql: "LEFT ALL JOIN",
        },
        ConvertTestCase {
            description: "a join sets join_use_nulls itself, after the union's order",
            query: "WITH t(i,x) AS (VALUES (1,2),(3,NULL)) SELECT a.i AS l FROM t a LEFT JOIN t b ON a.x=b.x UNION ALL SELECT i FROM t ORDER BY ALL",
            expected_sql: "ORDER BY `l` ASC NULLS LAST SETTINGS join_use_nulls = 1",
        },
        ConvertTestCase {
            description: "a moving sum widens before computing the frame",
            query: "WITH t(i,x) AS (VALUES (1,2),(2,NULL)) SELECT sum(x) OVER (ORDER BY i ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS r FROM t ORDER BY i",
            expected_sql: "sumOrNull(toInt128(`src`.`x`)) OVER (ORDER BY `src`.`i` ASC NULLS LAST ROWS BETWEEN 1 PRECEDING AND CURRENT ROW)",
        },
        ConvertTestCase {
            description: "order the whole union, not the second arm",
            query: "SELECT 2 AS a UNION SELECT 1 AS b ORDER BY ALL",
            expected_sql: "AS `combined` ORDER BY `a` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "row counts include NULLs and column counts skip them",
            query: "WITH t(x) AS (VALUES (1), (NULL)) SELECT count(*) AS n, count(x) AS present FROM t WHERE false",
            expected_sql: "toInt64(count(*)) AS `n`, toInt64(count(`src`.`x`)) AS `present`",
        },
        ConvertTestCase {
            description: "a quoted name and a unique key",
            query: r#"WITH t(i, "Full name") AS (VALUES (1, 'a'), (2, NULL)) SELECT a."full NAME" AS "Value" FROM t a WHERE i IS NOT NULL ORDER BY i DESC LIMIT 1"#,
            expected_sql: "ORDER BY `src`.`i` DESC NULLS LAST LIMIT 1",
        },
        ConvertTestCase {
            description: "the engine returns UInt8 for an uncast NULL test",
            query: "WITH t(x) AS (VALUES (1),(NULL)) SELECT x IS NULL AS r FROM t",
            expected_sql: "toBool(`src`.`x` IS NULL)",
        },
        ConvertTestCase {
            description: "the last Date32 day is day 365",
            query: "SELECT dayofyear(DATE '2299-12-31') AS r",
            expected_sql: "dateDiff('day', toDate32(",
        },
        ConvertTestCase {
            description: "a day shift preserves the six fractional digits",
            query: "SELECT TIMESTAMP '1999-12-31 23:59:59.999999' - INTERVAL 1 DAY AS r",
            expected_sql: ", -86400000000) AS `r`",
        },
        ConvertTestCase {
            description: "invalid text becomes a typed NULL",
            query: "WITH t(x) AS (VALUES ('12'), ('bad'), (NULL)) SELECT TRY_CAST(x AS INTEGER) AS r FROM t",
            expected_sql: "toInt32OrNull(`src`.`x`)",
        },
        ConvertTestCase {
            description: "nullable comparisons feed a searched CASE",
            query: "WITH t(x) AS (VALUES (1), (NULL)) SELECT CASE WHEN x > 0 THEN x ELSE 0 END AS r FROM t",
            expected_sql: "if((`src`.`x` > ",
        },
    ];
    for test_case in test_cases {
        let result = analyze_clickhouse(test_case.query);
        assert!(
            matches!(&result, Ok(c) if c.sql.contains(test_case.expected_sql)),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_unproven_inputs_when_converting_then_refuse() {
    let test_cases = [
        RefuseTestCase {
            description: "ClickHouse has no nullable array",
            query: "WITH t(i,x) AS (VALUES (1,[1]),(2,NULL)) SELECT length(x) AS r FROM t ORDER BY i",
            expected_reason: "NULL list",
        },
        RefuseTestCase {
            description: "a zero index reads no element",
            query: "WITH t(i,x,n) AS (VALUES (1,[1],0)) SELECT x[n] AS r FROM t ORDER BY i",
            expected_reason: "list index",
        },
        RefuseTestCase {
            description: "a list result has no typed comparison",
            query: "WITH t(i,x) AS (VALUES (1,[1])) SELECT x AS r FROM t ORDER BY i",
            expected_reason: "list result",
        },
        RefuseTestCase {
            description: "a row number can distinguish tied rows",
            query: "WITH t(i,x) AS (VALUES (1,2),(2,2)) SELECT row_number() OVER (ORDER BY x) AS r FROM t ORDER BY i",
            expected_reason: "window rank",
        },
        RefuseTestCase {
            description: "a union requires compatible input types",
            query: "SELECT 1 AS a UNION SELECT '1' AS b",
            expected_reason: "union types",
        },
        RefuseTestCase {
            description: "overflow in the second input row",
            query: "WITH t(x) AS (VALUES (1), (2147483647)) SELECT x + 1 AS r FROM t",
            expected_reason: "overflow",
        },
        RefuseTestCase {
            description: "integer division by zero",
            query: "SELECT 3 // 0 AS r",
            expected_reason: "division",
        },
        RefuseTestCase {
            description: "a NULL dividend does not protect intDiv from zero",
            query: "WITH t(i,x,y) AS (VALUES (1,NULL,0),(2,5,2)) SELECT x // y AS r FROM t ORDER BY i",
            expected_reason: "division",
        },
        RefuseTestCase {
            description: "a NULL dividend does not protect modulo from zero",
            query: "WITH t(i,x,y) AS (VALUES (1,NULL,0),(2,5,2)) SELECT x % y AS r FROM t ORDER BY i",
            expected_reason: "division",
        },
        RefuseTestCase {
            description: "different fractional spellings tie at the limit",
            query: "WITH t(i,x) AS (VALUES (0,TIMESTAMP '2024-02-01 01:01:02.0'),(1,TIMESTAMP '2024-02-01 01:01:02.00'),(2,TIMESTAMP '2024-02-01 01:01:01.000')) SELECT i FROM t ORDER BY x LIMIT 2",
            expected_reason: "order_by",
        },
        RefuseTestCase {
            description: "a non-ASCII case mapping",
            query: "WITH t(x) AS (VALUES ('OK'), ('É')) SELECT lower(x) AS r FROM t",
            expected_reason: "non-ASCII",
        },
        RefuseTestCase {
            description: "a millisecond timestamp is not a microsecond timestamp",
            query: "SELECT TIMESTAMP_MS '2024-02-29 10:11:12.345' AS r",
            expected_reason: "timestamp precision",
        },
        RefuseTestCase {
            description: "a microsecond below the DateTime64 lower bound",
            query: "SELECT TIMESTAMP '1900-01-01 00:00:00' - INTERVAL 1 MICROSECOND AS r",
            expected_reason: "timestamp range",
        },
        RefuseTestCase {
            description: "external table",
            query: "SELECT count(*) AS n FROM external_table",
            expected_reason: "from",
        },
        RefuseTestCase {
            description: "distinct count",
            query: "WITH t(x) AS (VALUES (1), (1)) SELECT count(DISTINCT x) AS n FROM t",
            expected_reason: "count",
        },
        RefuseTestCase {
            description: "unresolved ties",
            query: "WITH t(i,x) AS (VALUES (1,3), (1,2)) SELECT x FROM t ORDER BY i LIMIT 1",
            expected_reason: "order_by",
        },
        RefuseTestCase {
            description: "shadowed order",
            query: "WITH t(i,x) AS (VALUES (1,3), (2,2)) SELECT x AS i FROM t ORDER BY i LIMIT 1",
            expected_reason: "shadowed",
        },
        RefuseTestCase {
            description: "unordered limit",
            query: "WITH t(x) AS (VALUES (1), (2)) SELECT x FROM t LIMIT 1",
            expected_reason: "limit",
        },
        RefuseTestCase {
            description: "mixed types",
            query: "WITH t(x) AS (VALUES (1), ('2')) SELECT x FROM t",
            expected_reason: "fixture",
        },
        RefuseTestCase {
            description: "multiple statements",
            query: "SELECT 1 AS a; SELECT 2 AS b",
            expected_reason: "one",
        },
    ];
    for test_case in test_cases {
        let result = analyze_clickhouse(test_case.query);
        assert!(
            matches!(&result, Err(error) if error.reason.contains(test_case.expected_reason)),
            "{}: {result:?}",
            test_case.description
        );
    }
}

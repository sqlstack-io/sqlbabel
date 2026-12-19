//! Self-contained queries must keep DuckDB result names, types and NULL placement.

use crate::duckdb::analysis::main::analyze_snowflake::analyze_snowflake;
use crate::duckdb::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

#[test]
fn given_typed_queries_when_converting_then_preserve_names_and_order() {
    let test_cases = [
        ConvertTestCase {
            description: "a DOUBLE tie rounds down to the even digit",
            query: "SELECT CAST(1000000000000000.25e0 AS VARCHAR) AS n",
            expected_sql: "'1000000000000000.2'",
        },
        ConvertTestCase {
            description: "a nested DOUBLE tie rounds up to the even digit",
            query: "SELECT CAST(CAST(1000000000000000.75e0 AS DOUBLE) AS VARCHAR) AS n",
            expected_sql: "'1000000000000000.8'",
        },
        ConvertTestCase {
            description: "an omitted decimal scale is zero",
            query: "SELECT CAST(1.23 AS DECIMAL(8)) AS n",
            expected_sql: "CAST(1 AS NUMBER(8,0))",
        },
        ConvertTestCase {
            description: "an explicit decimal scale survives",
            query: "SELECT CAST(1.23 AS DECIMAL(8,2)) AS n",
            expected_sql: "CAST(1.23 AS NUMBER(8,2))",
        },
        ConvertTestCase {
            description: "a pre-epoch timestamp keeps its last microsecond",
            query: "SELECT extract(year FROM TIMESTAMP '1969-12-31 23:59:59.999999') AS y",
            expected_sql: "YEAR(CAST(TO_TIMESTAMP_NTZ(-1, 6) AS TIMESTAMP_NTZ(6)))",
        },
        ConvertTestCase {
            description: "Sunday is zero regardless of the Snowflake week start",
            query: "WITH t(x) AS (VALUES (CAST('2021-01-03' AS DATE)), (NULL)) SELECT weekday(x) AS n FROM t",
            expected_sql: "MOD(DAYOFWEEKISO(\"x\"), 7)",
        },
        ConvertTestCase {
            description: "week one can start in the previous calendar year",
            query: "WITH t(x) AS (VALUES (DATE '2024-12-31')) SELECT yearweek(x) AS n FROM t",
            expected_sql: "100 * YEAROFWEEKISO(\"x\") + WEEKISO(\"x\")",
        },
        ConvertTestCase {
            description: "the date part names an ISO year rather than a calendar year",
            query: "SELECT date_part('ISOYEAR', DATE '2021-01-03') AS y",
            expected_sql: "YEAROFWEEKISO(",
        },
        ConvertTestCase {
            description: "position takes the needle first and counts characters",
            query: "SELECT instr('aé', 'é') AS n",
            expected_sql: "POSITION(CAST('é' AS VARCHAR), CAST('aé' AS VARCHAR)) AS NUMBER(19,0)",
        },
        ConvertTestCase {
            description: "translate deletes the character without a replacement",
            query: "SELECT translate('éabc', 'éa', 'x') AS s",
            expected_sql: "TRANSLATE(CAST('éabc' AS VARCHAR), CAST('éa' AS VARCHAR), CAST('x' AS VARCHAR))",
        },
        ConvertTestCase {
            description: "unicode returns minus one on an empty string",
            query: "SELECT ord('') AS n",
            expected_sql: "= '', -1, UNICODE(",
        },
        ConvertTestCase {
            description: "default trim includes nonbreaking space and excludes tab",
            query: "SELECT trim(' a ') AS x",
            expected_sql: "TRIM(CAST(' a ' AS VARCHAR), ' \u{a0}\u{1680}",
        },
        ConvertTestCase {
            description: "decimal floor keeps precision and drops scale",
            query: "SELECT floor(CAST(-2.75 AS DECIMAL(6,2))) AS n",
            expected_sql: "FLOOR(CAST(-2.75 AS NUMBER(6,2))) AS NUMBER(6,0)",
        },
        ConvertTestCase {
            description: "integer ceiling returns DOUBLE unlike integer truncation",
            query: "SELECT ceiling(-8) AS n, trunc(-8) AS t",
            expected_sql: "AS FLOAT) AS FLOAT) AS \"n\"",
        },
        ConvertTestCase {
            description: "the sign of a double is a signed byte",
            query: "SELECT sign(CAST(-2.5 AS DOUBLE)) AS n",
            expected_sql: "SIGN(CAST('-2.5e0' AS FLOAT)) AS NUMBER(3,0)",
        },
        ConvertTestCase {
            description: "grouped distinct count keeps the signed result width",
            query: "WITH t(g,x) AS (VALUES (1,2), (1,2), (2,NULL)) SELECT g, count(DISTINCT x) AS n FROM t GROUP BY g ORDER BY g",
            expected_sql: "CAST(COUNT(DISTINCT \"x\") AS NUMBER(19,0))",
        },
        ConvertTestCase {
            description: "count all rows including nulls",
            query: "WITH t(x) AS (VALUES (3), (NULL)) SELECT count(*) AS n, min(x) AS lo FROM t",
            expected_sql: "COUNT(*)",
        },
        ConvertTestCase {
            description: "greatest ignores a missing argument",
            query: "SELECT greatest(1, CAST(NULL AS INTEGER), 4) AS result",
            expected_sql: "GREATEST_IGNORE_NULLS(",
        },
        ConvertTestCase {
            description: "concat skips nulls unlike double pipe",
            query: "SELECT concat('a', NULL, 'b') AS result",
            expected_sql: "COALESCE(NULL, '')",
        },
        ConvertTestCase {
            description: "typed comparison with no unknown outcome",
            query: "SELECT 2 IS DISTINCT FROM CAST(NULL AS INTEGER) AS result",
            expected_sql: "IS DISTINCT FROM",
        },
        ConvertTestCase {
            description: "both boolean operands preserve the range negation",
            query: "SELECT true AND (2 NOT BETWEEN 1 AND 3) AS result",
            expected_sql: "NOT BETWEEN",
        },
        ConvertTestCase {
            description: "signed integer magnitude",
            query: "SELECT abs(-7) AS n",
            expected_sql: "ABS(CAST(-7 AS NUMBER(10,0)))",
        },
        ConvertTestCase {
            description: "descending still defaults to NULLs last",
            query: "WITH t(Id, x) AS (VALUES (2, 'é'), (NULL, 'ab')) SELECT Id, strlen(x) AS bytes FROM t WHERE id > 0 ORDER BY id DESC",
            expected_sql: "ORDER BY \"Id\" DESC NULLS LAST",
        },
        ConvertTestCase {
            description: "qualified alias and explicit NULL placement",
            query: "WITH t AS (SELECT 1 AS i UNION ALL SELECT 2) SELECT a.i FROM t a ORDER BY i NULLS FIRST",
            expected_sql: "ORDER BY \"i\" ASC NULLS FIRST",
        },
        ConvertTestCase {
            description: "character length over a named VALUES fixture",
            query: "WITH t AS (SELECT * FROM (VALUES ('é')) AS v(x)) SELECT length(x) AS n FROM t",
            expected_sql: "LENGTH(\"x\")",
        },
    ];
    for test_case in test_cases {
        let result = analyze_snowflake(test_case.query);
        assert!(
            matches!(&result, Ok(c) if c.sql.contains(test_case.expected_sql)),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_unsafe_queries_when_converting_then_refuse() {
    let test_cases = [
        RefuseTestCase {
            description: "a negative scale fails binding",
            query: "SELECT CAST(1.23 AS DECIMAL(8,-1)) AS n",
            expected_reason: "literal",
        },
        RefuseTestCase {
            description: "a third decimal modifier cannot be dropped",
            query: "SELECT CAST(1.23 AS DECIMAL(8,2,2)) AS n",
            expected_reason: "literal",
        },
        RefuseTestCase {
            description: "an outer cast cannot hide a malformed decimal",
            query: "SELECT CAST(CAST(1.23 AS NUMERIC(8,2,2)) AS VARCHAR) AS n",
            expected_reason: "literal",
        },
        RefuseTestCase {
            description: "a large binary power has no proven text representation",
            query: "SELECT CAST(2.4178516392292583e24 AS VARCHAR) AS n",
            expected_reason: "literal",
        },
        RefuseTestCase {
            description: "infinite dates have no finite calendar representation",
            query: "SELECT year(DATE 'infinity') AS y",
            expected_reason: "literal",
        },
        RefuseTestCase {
            description: "returning a timestamp needs a separate type policy",
            query: "SELECT TIMESTAMP '2024-02-29 12:00:00' AS t",
            expected_reason: "type",
        },
        RefuseTestCase {
            description: "a row cannot choose the field to extract",
            query: "WITH t(x) AS (VALUES ('month')) SELECT date_part(x, DATE '2024-02-29') AS n FROM t",
            expected_reason: "literal",
        },
        RefuseTestCase {
            description: "equal zeros can return different signs from a minimum",
            query: "WITH t(x) AS (VALUES (CAST('-0.0' AS DOUBLE)), (CAST(0 AS DOUBLE))) SELECT min(x) AS v FROM t",
            expected_reason: "mixed signed zeros",
        },
        RefuseTestCase {
            description: "infinite DOUBLE values need separate comparison rules",
            query: "SELECT sign(CAST('Infinity' AS DOUBLE)) AS n",
            expected_reason: "literal",
        },
        RefuseTestCase {
            description: "position must not silently coerce numeric input to text",
            query: "SELECT instr('123', 2) AS n",
            expected_reason: "instr",
        },
        RefuseTestCase {
            description: "Snowflake rejects excess replacement characters",
            query: "SELECT translate('é', 'é', 'xy') AS s",
            expected_reason: "translate",
        },
        RefuseTestCase {
            description: "a non-grouping column cannot accompany a count",
            query: "WITH t(x) AS (VALUES (1)) SELECT x, count(*) AS n FROM t",
            expected_reason: "aggregate",
        },
        RefuseTestCase {
            description: "text and numeric arguments need different coercions",
            query: "SELECT coalesce(3, '2') AS result",
            expected_reason: "coalesce",
        },
        RefuseTestCase {
            description: "NULLIF takes its result type from the first argument even in parentheses",
            query: "SELECT nullif((NULL), 'a') AS result",
            expected_reason: "nullif",
        },
        RefuseTestCase {
            description: "DuckDB reverses grapheme clusters rather than individual code points",
            query: "SELECT reverse('a\u{301}b') AS x",
            expected_reason: "reverse",
        },
        RefuseTestCase {
            description: "signed minimum overflows",
            query: "SELECT abs(CAST(-128 AS TINYINT)) AS n",
            expected_reason: "abs",
        },
        RefuseTestCase {
            description: "mixed column",
            query: "WITH t(x) AS (VALUES (1), ('2')) SELECT x FROM t",
            expected_reason: "fixture",
        },
        RefuseTestCase {
            description: "unknown qualifier",
            query: "WITH t(x) AS (VALUES (1)) SELECT z.x FROM t",
            expected_reason: "qualifier",
        },
        RefuseTestCase {
            description: "shadowed order key",
            query: "WITH t(x) AS (VALUES (1)) SELECT 2 AS x FROM t ORDER BY x",
            expected_reason: "order_by",
        },
        RefuseTestCase {
            description: "ambiguous names",
            query: "SELECT 1 AS x, 2 AS X",
            expected_reason: "duplicate result name",
        },
        RefuseTestCase {
            description: "external relation",
            query: "SELECT x FROM items",
            expected_reason: "from",
        },
        RefuseTestCase {
            description: "effects",
            query: "DELETE FROM items",
            expected_reason: "select",
        },
    ];
    for test_case in test_cases {
        let result = analyze_snowflake(test_case.query);
        assert!(
            matches!(&result, Err(error) if error.reason.contains(test_case.expected_reason)),
            "{}: {result:?}",
            test_case.description
        );
    }
}

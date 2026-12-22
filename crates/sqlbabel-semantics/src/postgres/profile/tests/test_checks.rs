use sqlbabel_syntax::Dialect;

use crate::dialects::constants::POSTGRES;
use crate::lineage::_helpers::findings::statement::statement_findings;
use crate::lineage::models::LineageContext;
use crate::lineage::tests::helpers::{
    found_findings, owned_findings, shadowing_readings, typed_duckdb_shop_schema,
};
use crate::lineage::tests::test_types::{
    QueryFindingsTestCase, ShadowingReadings, ShadowingTestCase,
};
use crate::postgres::profile::tests::helpers::{
    native_postgres_statement, typed_postgres_shop_schema,
};

#[test]
fn given_a_postgres_query_when_checking_scope_rules_then_only_postgres_errors_are_found() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "DISTINCT ON may order by columns it does not select",
            sql: "SELECT DISTINCT ON (status) status, quantity FROM orders \
                  ORDER BY status, ordered_at DESC",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a CTE column list may name fewer columns than the CTE outputs",
            sql: "WITH c(a) AS (SELECT id, quantity FROM orders) SELECT a FROM c",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a CTE column list naming more columns than the CTE outputs is an error",
            sql: "WITH c(a, b) AS (SELECT id FROM orders) SELECT a FROM c",
            expected_findings: &[(
                "E223",
                "CTE column alias count does not match its output column count",
                24,
            )],
        },
    ];
    let schema = typed_duckdb_shop_schema();
    for test_case in test_cases {
        assert_eq!(
            found_findings(test_case.sql, (Dialect::PostgreSQL, &POSTGRES, &schema)),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_postgres_query_when_checking_types_and_names_then_findings_follow_postgresql_18_6() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "ORDER BY a grouped name two bare columns give, one qualified (18.6: runs)",
            sql: "SELECT o.status, status FROM orders AS o GROUP BY status ORDER BY status",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "GROUP BY reads the input column an aggregate output shadows",
            sql: "SELECT SUM(quantity) AS quantity FROM orders GROUP BY quantity ORDER BY quantity",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an integer WHERE condition (18.6: 42804)",
            sql: "SELECT id FROM orders WHERE quantity",
            expected_findings: &[(
                "E211",
                "WHERE expects a boolean predicate, found integer",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "a string literal WHERE condition converts to BOOLEAN (18.6: accepted)",
            sql: "SELECT id FROM orders WHERE 'true'",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an integer AND operand (18.6: 42804)",
            sql: "SELECT id FROM orders, shipments WHERE quantity AND rush",
            expected_findings: &[(
                "E211",
                "Logical left operand expects boolean, found integer",
                39,
            )],
        },
        QueryFindingsTestCase {
            description: "text compared with an integer column is an error, not a runtime cast (18.6: 42883)",
            sql: "SELECT id FROM orders WHERE status = quantity",
            expected_findings: &[(
                "E217",
                "Incompatible comparison between string and integer",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "an integer compared with a boolean (18.6: 42883)",
            sql: "SELECT id FROM orders, shipments WHERE quantity = rush",
            expected_findings: &[(
                "E217",
                "Incompatible comparison between integer and boolean",
                39,
            )],
        },
        QueryFindingsTestCase {
            description: "UNION of text and integer columns (18.6: 42804)",
            sql: "SELECT status FROM orders UNION SELECT quantity FROM orders",
            expected_findings: &[(
                "E215",
                "UNION column 1 has incompatible types: string vs integer",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "UNION of boolean and integer (18.6: 42804)",
            sql: "SELECT rush FROM shipments UNION SELECT 1",
            expected_findings: &[(
                "E215",
                "UNION column 1 has incompatible types: boolean vs integer",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "a string literal UNION an integer converts (18.6: accepted)",
            sql: "SELECT '5' UNION SELECT quantity FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "integer plus text (18.6: 42883)",
            sql: "SELECT quantity + status FROM orders",
            expected_findings: &[(
                "E212",
                "Arithmetic operation expects numeric-compatible operands, found integer and string",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "interval times and over a number, date plus time, date minus timestamp \
                          and time minus time (18.6: accepted)",
            sql: "SELECT took * 2, took / 2, shipped_on + cutoff, shipped_on - shipped_at, \
                  cutoff - cutoff FROM shipments",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a number over an interval (18.6: 42883)",
            sql: "SELECT 2 / took FROM shipments",
            expected_findings: &[(
                "E212",
                "Arithmetic operation expects numeric-compatible operands, found integer and interval",
                11,
            )],
        },
        QueryFindingsTestCase {
            description: "NULLIF of text and an integer is an error (18.6: 42883)",
            sql: "SELECT nullif(status, quantity) FROM orders",
            expected_findings: &[("E213", "Cannot unify string and integer", 14)],
        },
        QueryFindingsTestCase {
            description: "UPPER of an integer, which PostgreSQL does not cast (18.6: 42883)",
            sql: "SELECT upper(quantity) FROM orders",
            expected_findings: &[(
                "E213",
                "Function 'upper' argument 1 expects String, found integer",
                13,
            )],
        },
        QueryFindingsTestCase {
            description: "a timestamp cast to an integer (18.6: 42846)",
            sql: "SELECT ordered_at::int FROM orders",
            expected_findings: &[("E218", "Cannot cast timestamp to integer", 7)],
        },
        QueryFindingsTestCase {
            description: "two CTEs of one name (18.6: 42712)",
            sql: "WITH c AS (SELECT 1), c AS (SELECT 2) SELECT * FROM c",
            expected_findings: &[("E233", "Duplicate CTE name 'c'", 45)],
        },
        QueryFindingsTestCase {
            description: "an output name inside an ORDER BY expression (18.6: 42703)",
            sql: "SELECT quantity AS q FROM orders ORDER BY q + 1",
            expected_findings: &[("E201", "Unknown column 'q' in table 'orders'", 42)],
        },
        QueryFindingsTestCase {
            description: "a parenthesized output name as the ORDER BY key (18.6: accepted)",
            sql: "SELECT quantity AS q FROM orders ORDER BY (q)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an output name in WHERE (18.6: 42703)",
            sql: "SELECT quantity AS q FROM orders WHERE q > 1",
            expected_findings: &[("E201", "Unknown column 'q' in table 'orders'", 39)],
        },
        QueryFindingsTestCase {
            description: "an output name in ROLLUP (18.6: accepted)",
            sql: "SELECT quantity AS q FROM orders GROUP BY ROLLUP (q)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a GROUP BY position past the select list, reported before the ungrouped column (18.6: 42P10)",
            sql: "SELECT quantity FROM orders GROUP BY 2",
            expected_findings: &[("E281", "GROUP BY position is not in the select list", 0)],
        },
        QueryFindingsTestCase {
            description: "a GROUP BY position past the select list beside an ungrouped column, the position reported alone (18.6: 42P10)",
            sql: "SELECT quantity, status FROM orders GROUP BY 1, 3",
            expected_findings: &[("E281", "GROUP BY position is not in the select list", 0)],
        },
        QueryFindingsTestCase {
            description: "a GROUP BY position in the select list leaves another column ungrouped (18.6: 42803)",
            sql: "SELECT quantity, status FROM orders GROUP BY 1",
            expected_findings: &[(
                "E230",
                "Column must be grouped or used in an aggregate function",
                17,
            )],
        },
        QueryFindingsTestCase {
            description: "an output name in HAVING is neither known nor grouped (18.6: 42703)",
            sql: "SELECT quantity AS q FROM orders GROUP BY quantity HAVING q > 1",
            expected_findings: &[
                (
                    "E230",
                    "Column must be grouped or used in an aggregate function",
                    58,
                ),
                ("E201", "Unknown column 'q' in table 'orders'", 58),
            ],
        },
        QueryFindingsTestCase {
            description: "system columns of a stored table (18.6: accepted)",
            sql: "SELECT ctid, xmin FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a system column of two stored tables (18.6: 42702)",
            sql: "SELECT ctid FROM orders, customers",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'ctid' found in 2 referenced tables",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a derived table has no system columns (18.6: 42703)",
            sql: "SELECT ctid FROM (SELECT id FROM orders) s",
            expected_findings: &[("E201", "Unknown column 'ctid' in table 's'", 7)],
        },
        QueryFindingsTestCase {
            description: "a quoted upper-case system column name (18.6: 42703)",
            sql: "SELECT \"CTID\" FROM orders",
            expected_findings: &[("E201", "Unknown column 'ctid' in table 'orders'", 7)],
        },
        QueryFindingsTestCase {
            description: "a ranking function without OVER (18.6: 42809)",
            sql: "SELECT row_number() AS position FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 0)],
        },
        QueryFindingsTestCase {
            description: "a distribution function without OVER (18.6: 42809)",
            sql: "SELECT quantity, cume_dist() FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 0)],
        },
        QueryFindingsTestCase {
            description: "nth_value without OVER inside an expression (18.6: 42809)",
            sql: "SELECT nth_value(quantity, 2) + 1 FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 17)],
        },
        QueryFindingsTestCase {
            description: "a word compared with a decimal column (18.6: 22P02)",
            sql: "SELECT id FROM orders WHERE price > 'placed'",
            expected_findings: &[(
                "E218",
                "Comparison contains an invalid coercible literal",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "a decimal compared with an integer column (18.6: 22P02)",
            sql: "SELECT id FROM orders WHERE quantity = '1.5'",
            expected_findings: &[(
                "E218",
                "Comparison contains an invalid coercible literal",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "integers PostgreSQL reads in hex, octal, binary and with underscores (18.6: accepted)",
            sql: "SELECT id FROM orders WHERE quantity IN (' 12 ', '0x1F', '0o17', '0b101', '1_000', '+5')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an IN list holding a word beside an integer (18.6: 22P02)",
            sql: "SELECT id FROM orders WHERE quantity IN ('1', 'many')",
            expected_findings: &[("E218", "IN list contains an invalid coercible literal", 28)],
        },
        QueryFindingsTestCase {
            description: "numbers some numeric type reads: NaN, inf, an exponent, underscores, hex (18.6: accepted)",
            sql: "SELECT id FROM orders WHERE price IN ('NaN', '-inf', '1e3', '1_000.5', '.5', '0x1F')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a misplaced underscore no numeric type reads (18.6: 22P02)",
            sql: "SELECT id FROM orders WHERE price < '1._5'",
            expected_findings: &[(
                "E218",
                "Comparison contains an invalid coercible literal",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "a date that does not exist, in BETWEEN (18.6: 22008)",
            sql: "SELECT rush FROM shipments WHERE shipped_on BETWEEN '2026-01-01' AND '2026-02-30'",
            expected_findings: &[("E218", "BETWEEN contains an invalid coercible literal", 33)],
        },
        QueryFindingsTestCase {
            description: "a leap second, a spaced day word and epoch (18.6: accepted)",
            sql: "SELECT rush FROM shipments WHERE shipped_at IN ('2026-01-01 23:59:60', ' today ', 'epoch')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a word that is no timestamp (18.6: 22007)",
            sql: "SELECT rush FROM shipments WHERE shipped_at > 'placed'",
            expected_findings: &[(
                "E218",
                "Comparison contains an invalid coercible literal",
                33,
            )],
        },
        QueryFindingsTestCase {
            description: "boolean prefixes, on and off (18.6: accepted)",
            sql: "SELECT rush FROM shipments WHERE rush IN ('tr', 'ye', 'n', 'on', 'of', 'off') AND 'on'",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a lone o is neither on nor off (18.6: 22P02)",
            sql: "SELECT rush FROM shipments WHERE rush = 'o'",
            expected_findings: &[(
                "E218",
                "Comparison contains an invalid coercible literal",
                33,
            )],
        },
        QueryFindingsTestCase {
            description: "window functions with OVER, plain aggregates and a windowed subquery (18.6: accepted)",
            sql: "SELECT row_number() OVER (), cume_dist() OVER (ORDER BY quantity), max(quantity) OVER (), \
                  (SELECT nth_value(id, 2) OVER (ORDER BY id) FROM orders LIMIT 1) FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unknown column beside a sub-select's name, which reads as its whole row (18.6: 42703)",
            sql: "SELECT t, nope FROM (SELECT 1 AS a) AS t",
            expected_findings: &[("E201", "Unknown column 'nope' in table 't'", 10)],
        },
        QueryFindingsTestCase {
            description: "an unknown column with no FROM item (18.6: 42703)",
            sql: "SELECT nope",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                7,
            )],
        },
    ];
    let schema = typed_postgres_shop_schema();
    for test_case in test_cases {
        assert_eq!(
            found_findings(test_case.sql, (Dialect::PostgreSQL, &POSTGRES, &schema)),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_row_values_and_bytea_date_add_or_regexp_replace_calls_when_checking_then_findings_follow_postgresql_18_6()
 {
    let test_cases = [
        QueryFindingsTestCase {
            description: "ROW ( ... ) IN a sub-select of its width (18.6: accepted)",
            sql: "SELECT ( ROW ( 1 , 2 ) IN ( SELECT 1 , 2 ) )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "ROW ( ... ) IN a sub-select of another width, which the rule E254 also refuses (18.6: 42601)",
            sql: "SELECT ( ROW ( 1 , 2 ) IN ( SELECT 1 , 2 , 3 ) )",
            expected_findings: &[
                (
                    "E254",
                    "Row of 2 values compared with a sub-select of 3 columns",
                    0,
                ),
                ("E216", "IN subquery returns 3 columns, expected 2", 0),
            ],
        },
        QueryFindingsTestCase {
            description: "ROW ( ... ) compared with a sub-select of its width (18.6: accepted)",
            sql: "SELECT ( ROW ( 1 , 2 ) < ( SELECT 1 , 2 ) )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a row compared equal with a sub-select of its width (18.6: accepted)",
            sql: "SELECT ( 1 , 2 ) = ( SELECT 1 , 2 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "ROW ( ... ) IN a sub-select of its width, unparenthesized (18.6: accepted)",
            sql: "SELECT ROW ( 1 , 2 ) IN ( SELECT 1 , 2 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a row compared less with a sub-select of its width (18.6: accepted)",
            sql: "SELECT ( 1 , 2 ) < ( SELECT 1 , 2 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a row compared equal with a sub-select of another width (18.6: 42601)",
            sql: "SELECT ( 1 , 2 ) = ( SELECT 1 , 2 , 3 )",
            expected_findings: &[
                (
                    "E254",
                    "Row of 2 values compared with a sub-select of 3 columns",
                    0,
                ),
                ("E216", "Row comparison has different column counts", 0),
            ],
        },
        QueryFindingsTestCase {
            description: "ROW ( ... ) compared with a sub-select of another width (18.6: 42601)",
            sql: "SELECT ( ROW ( 1 , 2 ) < ( SELECT 1 , 2 , 3 ) )",
            expected_findings: &[
                (
                    "E254",
                    "Row of 2 values compared with a sub-select of 3 columns",
                    0,
                ),
                ("E216", "Row comparison has different column counts", 0),
            ],
        },
        QueryFindingsTestCase {
            description: "a sub-select of two columns on the left of a row, a scalar sub-select (18.6: 42601)",
            sql: "SELECT ( SELECT 1 , 2 ) = ( 1 , 2 )",
            expected_findings: &[("E216", "Scalar subquery must return one column", 0)],
        },
        QueryFindingsTestCase {
            description: "a number compared with a sub-select of two columns (18.6: 42601)",
            sql: "SELECT ( 1 < ( SELECT 1 , 2 ) )",
            expected_findings: &[("E216", "Scalar subquery must return one column", 0)],
        },
        QueryFindingsTestCase {
            description: "bytea trims, substr and reverse, a literal read as bytea (18.6: accepted)",
            sql: "SELECT LTRIM ( BYTEA 'ab' , BYTEA 'ab' ) , RTRIM ( 'ab' , BYTEA 'ab' ) , \
                  SUBSTR ( BYTEA 'ab' , 1 , 1 ) , REVERSE ( BYTEA 'ab' )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "ltrim of bytea with one argument, which only text has (18.6: 42883)",
            sql: "SELECT LTRIM ( BYTEA 'ab' )",
            expected_findings: &[
                (
                    "E213",
                    "Function 'ltrim' argument 1 expects String, found binary",
                    0,
                ),
                ("E288", "function ltrim(bytea) does not exist", 7),
            ],
        },
        QueryFindingsTestCase {
            description: "btrim of bytea with one argument (18.6: 42883)",
            sql: "SELECT BTRIM ( BYTEA 'ab' )",
            expected_findings: &[("E288", "function btrim(bytea) does not exist", 7)],
        },
        QueryFindingsTestCase {
            description: "rtrim of a cast to bytea with one argument (18.6: 42883)",
            sql: "SELECT RTRIM ( CAST ( 'ab' AS BYTEA ) )",
            expected_findings: &[
                (
                    "E213",
                    "Function 'rtrim' argument 1 expects String, found binary",
                    0,
                ),
                ("E288", "function rtrim(bytea) does not exist", 7),
            ],
        },
        QueryFindingsTestCase {
            description: "TRIM of bytea without the bytes to trim, which calls btrim of one bytea (18.6: 42883)",
            sql: "SELECT TRIM ( BOTH FROM ( 'ab' :: bytea ) )",
            expected_findings: &[("E288", "function btrim(bytea) does not exist", 7)],
        },
        QueryFindingsTestCase {
            description: "the trims of bytea with the bytes to trim, and of text with one argument (18.6: accepted)",
            sql: "SELECT BTRIM ( BYTEA 'ab' , BYTEA 'a' ) , TRIM ( BOTH BYTEA 'a' FROM BYTEA 'ab' ) , \
                  BTRIM ( 'ab' ) , LTRIM ( CAST ( 'ab' AS text ) ) , TRIM ( 'ab' )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "substr and reverse of a bit string, which only bytea and text have (18.6: 42883)",
            sql: "SELECT SUBSTR ( B'101' , 1 , 2 ) , REVERSE ( CAST ( '101' AS BIT ( 3 ) ) )",
            expected_findings: &[
                (
                    "E213",
                    "Function 'substring' argument 1 expects String, found binary",
                    0,
                ),
                (
                    "E213",
                    "Function 'reverse' argument 1 expects a string argument, found binary",
                    0,
                ),
            ],
        },
        QueryFindingsTestCase {
            description: "the bit string functions, SUBSTRING written with FROM and FOR or with commas (18.6: accepted)",
            sql: "SELECT LENGTH ( B'101' ) , BIT_LENGTH ( B'101' ) , OCTET_LENGTH ( B'101' ) , \
                  SUBSTRING ( B'101' FROM 1 FOR 2 ) , SUBSTRING ( B'101' , 1 , 2 ) , POSITION ( B'1' IN B'101' ) , \
                  OVERLAY ( B'101' PLACING B'0' FROM 1 ) , GET_BIT ( B'101' , 1 )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a bytea trim by an integer (18.6: 42883)",
            sql: "SELECT LTRIM ( BYTEA 'ab' , 1 )",
            expected_findings: &[(
                "E213",
                "Function 'ltrim' argument 2 expects Binary, found integer",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "a bytea substr from a numeric, which no implicit cast makes an integer (18.6: 42883)",
            sql: "SELECT SUBSTR ( BYTEA 'ab' , 1.5 )",
            expected_findings: &[(
                "E213",
                "Function 'substring' argument 2 expects Integer, found numeric",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "reverse of a date (18.6: 42883)",
            sql: "SELECT REVERSE ( DATE '2026-01-01' )",
            expected_findings: &[(
                "E213",
                "Function 'reverse' argument 1 expects a string or binary argument, found date",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "date_add of a timestamp or date and an interval, with a zone (18.6: accepted)",
            sql: "SELECT DATE_ADD ( TIMESTAMPTZ '2026-01-01' , INTERVAL '1 day' ) , \
                  DATE_ADD ( DATE '2026-01-01' , INTERVAL '1 day' , 'UTC' )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "date_add of a time (18.6: 42883)",
            sql: "SELECT DATE_ADD ( TIME '10:00' , INTERVAL '1 day' )",
            expected_findings: &[(
                "E213",
                "Function 'dateadd' argument 1 expects Timestamp, found time",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "date_add of two timestamps (18.6: 42883)",
            sql: "SELECT DATE_ADD ( TIMESTAMPTZ '2026-01-01' , TIMESTAMPTZ '2026-01-01' )",
            expected_findings: &[(
                "E213",
                "Function 'dateadd' argument 2 expects Interval, found timestamp",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "regexp_replace from a start position, the Nth match and flags (18.6: accepted)",
            sql: "SELECT REGEXP_REPLACE ( 'day' , 'day' , 'day' , 1 , 1 , 'g' )",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "regexp_replace from a numeric start (18.6: 42883)",
            sql: "SELECT REGEXP_REPLACE ( 'day' , 'day' , 'day' , 1.5 )",
            expected_findings: &[(
                "E213",
                "Function 'regexp_replace' argument 4 expects String, found numeric",
                0,
            )],
        },
    ];
    let schema = typed_postgres_shop_schema();
    for test_case in test_cases {
        let context = LineageContext {
            profile: &POSTGRES,
            schema: &schema,
            sql: Some(test_case.sql),
        };
        let found: Vec<(&'static str, String, usize)> =
            statement_findings(&native_postgres_statement(test_case.sql), context)
                .into_iter()
                .map(|finding| {
                    (
                        finding.code,
                        finding.message,
                        finding.span.map_or(0, |span| span.start),
                    )
                })
                .collect();
        assert_eq!(
            found,
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_postgres_output_named_like_its_input_when_checking_grouping_then_the_name_reads_as_the_engine_reads_it()
 {
    let schema = typed_postgres_shop_schema();
    let test_cases = [ShadowingTestCase {
        description: "SUM(quantity) AS quantity beside its input column",
        column: "quantity",
        expected_readings: ShadowingReadings {
            plain_names: None,
            order_expression: Some("E230"),
            having: Some("E230"),
            duplicate_order: Some("E221"),
            equal_duplicate_order: None,
            duplicate_having: Some("E230"),
            grouped_duplicate_order: Some("E221"),
        },
    }];
    for test_case in test_cases {
        assert_eq!(
            shadowing_readings(
                &|sql| found_findings(sql, (Dialect::PostgreSQL, &POSTGRES, &schema)),
                test_case.column
            ),
            test_case.expected_readings,
            "{}",
            test_case.description
        );
    }
}

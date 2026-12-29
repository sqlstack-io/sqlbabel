use crate::helpers::{
    convert_outcome, convert_streams, converted_column_names, names, run_convert,
};
use crate::test_types::{ColumnNameTestCase, ConvertTestCase, PlacedNameTestCase};

const UNALIASED_PROJECT: &str = "tests/cli/fixtures/unaliased_items";
const UNVERIFIED_NAME: &str = "can't be sure of the name Snowflake gives it";
const INTEGER_ORDERS_PROJECT: &str = "tests/cli/fixtures/integer_orders";
/// The 392-character sum's name: its first 255 characters, ending in "52 + ", as recorded.
const LONG_NAME: &str = "X + 1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + 10 + 11 + 12 + 13 + 14 + 15 + 16 + 17 + 18 + 19 + 20 + 21 + 22 + 23 + 24 + 25 + 26 + 27 + 28 + 29 + 30 + 31 + 32 + 33 + 34 + 35 + 36 + 37 + 38 + 39 + 40 + 41 + 42 + 43 + 44 + 45 + 46 + 47 + 48 + 49 + 50 + 51 + 52 + ";

#[test]
fn given_unaliased_items_when_converted_and_run_on_duckdb_then_they_take_snowflakes_names() {
    let test_cases = [
        ColumnNameTestCase {
            description: "aggregates and a literal, named as recorded",
            sql: "SELECT COUNT(*), 'MiXeD text', Count( DISTINCT n ) FROM (SELECT 1 AS n) AS input",
            flags: &[],
            expected_names: vec![
                "COUNT(*)".to_owned(),
                "'MIXED TEXT'".to_owned(),
                "COUNT( DISTINCT N )".to_owned(),
            ],
        },
        ColumnNameTestCase {
            description: "a column-and-number expression across a line break keeps the break",
            sql: "SELECT n\n  + 1 FROM (SELECT 1 AS n) AS input",
            flags: &[],
            expected_names: vec!["N\n  + 1".to_owned()],
        },
        ColumnNameTestCase {
            description: "ROUND and the current-time items, named as recorded",
            sql: "SELECT ROUND(n, 1), ROUND(n), round( n, 0 ), current_date(), CURRENT_DATE, \
                  CURRENT_TIMESTAMP() FROM (SELECT 1.25 AS n) AS input",
            flags: &[],
            expected_names: vec![
                "ROUND(N, 1)".to_owned(),
                "ROUND(N)".to_owned(),
                "ROUND( N, 0 )".to_owned(),
                "CURRENT_DATE()".to_owned(),
                "CURRENT_DATE".to_owned(),
                "CURRENT_TIMESTAMP()".to_owned(),
            ],
        },
        ColumnNameTestCase {
            description: "an alias spelled as the current-time keyword runs on DuckDB",
            sql: "SELECT CURRENT_DATE() AS current_date, CURRENT_TIMESTAMP() AS current_timestamp",
            flags: &[],
            expected_names: vec!["CURRENT_DATE".to_owned(), "CURRENT_TIMESTAMP".to_owned()],
        },
        ColumnNameTestCase {
            description: "DISTINCT aggregates, named as recorded",
            sql: "SELECT SUM(DISTINCT n), MAX(DISTINCT n) FROM (SELECT 1.25 AS n) AS input",
            flags: &[],
            expected_names: vec!["SUM(DISTINCT N)".to_owned(), "MAX(DISTINCT N)".to_owned()],
        },
        ColumnNameTestCase {
            description: "COALESCE of three and of numbers, a text cast and a spaced call, as recorded",
            sql: "SELECT COALESCE(n, 0, 1), COALESCE(1, 2), CAST(g AS INTEGER), lower(g ) \
                  FROM (SELECT 1.25 AS n, '7' AS g) AS input",
            flags: &[],
            expected_names: vec![
                "COALESCE(N, 0, 1)".to_owned(),
                "COALESCE(1, 2)".to_owned(),
                "CAST(G AS INTEGER)".to_owned(),
                "LOWER(G )".to_owned(),
            ],
        },
        ColumnNameTestCase {
            description: "numbers keep their written form, upper-cased",
            sql: "SELECT 1.50, 1e3, -2, +1, NULL, false",
            flags: &[],
            expected_names: vec![
                "1.50".to_owned(),
                "1E3".to_owned(),
                "-2".to_owned(),
                "+1".to_owned(),
                "NULL".to_owned(),
                "FALSE".to_owned(),
            ],
        },
        ColumnNameTestCase {
            description: "a complete PIVOT alias list replaces delimited grouping and key names",
            sql: "SELECT * FROM (SELECT 3 AS \"Sales Area\", 'O''Brien' AS k, 9 AS amount) \
                  PIVOT(MAX(amount) FOR k IN ('O''Brien')) AS p(region, high)",
            flags: &[],
            expected_names: names(&["REGION", "HIGH"]),
        },
        ColumnNameTestCase {
            description: "a PIVOT without an alias list names each key column by its quoted text",
            sql: "SELECT * FROM (SELECT * FROM (VALUES (1, 'web', 2.5), (1, 'Store B', 1.0)) \
                  AS v(order_id, channel, total)) PIVOT(SUM(total) FOR channel IN ('web', 'Store B'))",
            flags: &[],
            expected_names: vec![
                "ORDER_ID".to_owned(),
                "'web'".to_owned(),
                "'Store B'".to_owned(),
            ],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_column_names(test_case.sql, test_case.flags),
            test_case.expected_names,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_unaliased_expressions_from_the_receipts_when_run_on_duckdb_then_they_take_snowflakes_names()
 {
    let test_cases = [
        ColumnNameTestCase {
            description: "a first query's basics: arithmetic, the clock, a cast, IFF, DATE_TRUNC and ||",
            sql: "SELECT 1 + 1, CURRENT_DATE(), x::VARCHAR, IFF(x > 1, 'big', 'small'), \
                  DATE_TRUNC('month', ts), a || b, total - discount FROM (SELECT 2 AS x, 'p' AS a, \
                  'q' AS b, 10.50 AS total, 1.25 AS discount, \
                  '2024-03-15 10:30:00'::TIMESTAMP_NTZ AS ts) AS input",
            flags: &[],
            expected_names: names(&[
                "1 + 1",
                "CURRENT_DATE()",
                "X::VARCHAR",
                "IFF(X > 1, 'BIG', 'SMALL')",
                "DATE_TRUNC('MONTH', TS)",
                "A || B",
                "TOTAL - DISCOUNT",
            ]),
        },
        ColumnNameTestCase {
            description: "nested expressions keep their spacing, tabs and comments, upper-cased",
            sql: "SELECT (total - discount) * 2, iff(x is null, 0, x), CAST(total - discount AS VARCHAR), \
                  DATEADD(day, 1, d), a  ||  b, x\t+ 1, NOT x > 1, x % 2, -x, x /* note */ + 1 \
                  FROM (SELECT 2 AS x, 'p' AS a, 'q' AS b, 10.50 AS total, 1.25 AS discount, \
                  '2024-03-15'::DATE AS d) AS input",
            flags: &[],
            expected_names: names(&[
                "(TOTAL - DISCOUNT) * 2",
                "IFF(X IS NULL, 0, X)",
                "CAST(TOTAL - DISCOUNT AS VARCHAR)",
                "DATEADD(DAY, 1, D)",
                "A  ||  B",
                "X\t+ 1",
                "NOT X > 1",
                "X % 2",
                "-X",
                "X /* NOTE */ + 1",
            ]),
        },
        ColumnNameTestCase {
            description: "literals are named as written, numbers too, and typed literals with their keyword",
            sql: "SELECT 1., .5, 1e3, 1E-2, -0.25, true, 'text', date '2024-01-01', \
                  TIMESTAMP '2024-01-01 10:00:00'",
            flags: &[],
            expected_names: names(&[
                "1.",
                ".5",
                "1E3",
                "1E-2",
                "-0.25",
                "TRUE",
                "'TEXT'",
                "DATE '2024-01-01'",
                "TIMESTAMP '2024-01-01 10:00:00'",
            ]),
        },
        ColumnNameTestCase {
            description: "casts to text, TRY_CAST, CASE and literal arithmetic, as recorded",
            sql: "SELECT CAST(total AS VARCHAR), total::VARCHAR, TO_VARCHAR(total), \
                  TRY_CAST(status AS VARCHAR), CASE WHEN total > 100 THEN 'big' ELSE 'small' END, \
                  1 / 2, 'a' || 'b' FROM (SELECT 10.50 AS total, 'open' AS status) AS input",
            flags: &[],
            expected_names: names(&[
                "CAST(TOTAL AS VARCHAR)",
                "TOTAL::VARCHAR",
                "TO_VARCHAR(TOTAL)",
                "TRY_CAST(STATUS AS VARCHAR)",
                "CASE WHEN TOTAL > 100 THEN 'BIG' ELSE 'SMALL' END",
                "1 / 2",
                "'A' || 'B'",
            ]),
        },
        ColumnNameTestCase {
            description: "MIN and MAX of an expression, as recorded",
            sql: "SELECT MIN(total), max(total) - min(total) FROM (SELECT 10.50 AS total) AS input",
            flags: &[],
            expected_names: names(&["MIN(TOTAL)", "MAX(TOTAL) - MIN(TOTAL)"]),
        },
        ColumnNameTestCase {
            description: "a name longer than 255 characters is cut there, as recorded",
            sql: "SELECT x + 1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + 10 + 11 + 12 + 13 + 14 + 15 + 16 + 17 + 18 + 19 + 20 + 21 + 22 + 23 + 24 + 25 + 26 + 27 + 28 + 29 + 30 + 31 + 32 + 33 + 34 + 35 + 36 + 37 + 38 + 39 + 40 + 41 + 42 + 43 + 44 + 45 + 46 + 47 + 48 + 49 + 50 + 51 + 52 + 53 + 54 + 55 + 56 + 57 + 58 + 59 + 60 + 61 + 62 + 63 + 64 + 65 + 66 + 67 + 68 + 69 + 70 + 71 + 72 + 73 + 74 + 75 + 76 + 77 + 78 + 79 + 80 FROM (SELECT 1 AS x) AS input",
            flags: &[],
            expected_names: vec![LONG_NAME.to_owned()],
        },
        ColumnNameTestCase {
            description: "a comment after an unaliased item is dropped from its name, as recorded",
            sql: "SELECT 1 -- trailing comment\n, 1.5 /* c */, TRUE -- c\n, x -- c\nFROM (SELECT 1 AS x) AS input",
            flags: &[],
            expected_names: names(&["1", "1.5", "TRUE", "X"]),
        },
        ColumnNameTestCase {
            description: "a line comment elsewhere in the statement leaves typed literals named as written",
            sql: "-- daily figures\nSELECT DATE '2024-01-01', TIMESTAMP '2024-01-01 10:00:00' -- last\n",
            flags: &[],
            expected_names: names(&["DATE '2024-01-01'", "TIMESTAMP '2024-01-01 10:00:00'"]),
        },
        ColumnNameTestCase {
            description: "SUBSTR, FLOOR, CEIL, NULLIF, TO_DATE and MONTH in any case, as recorded",
            sql: "SELECT SUBSTR(status, 1, 3), fLoor(tOTaL), CEIL(total), NUlLIf(staTus, 'shipped'), \
                  tO_dATe(OrDERED_AT), MONTH(ordered_at) FROM (SELECT 'shipped' AS status, \
                  10.50 AS total, '2024-03-15 10:30:00'::TIMESTAMP_NTZ AS ordered_at) AS input",
            flags: &[],
            expected_names: names(&[
                "SUBSTR(STATUS, 1, 3)",
                "FLOOR(TOTAL)",
                "CEIL(TOTAL)",
                "NULLIF(STATUS, 'SHIPPED')",
                "TO_DATE(ORDERED_AT)",
                "MONTH(ORDERED_AT)",
            ]),
        },
        ColumnNameTestCase {
            description: "empty text, a $n position and a one-key VARIANT path, as recorded",
            sql: "SELECT '', $2, payload:page FROM (SELECT 'shipped' AS status, 10.50 AS total, \
                  PARSE_JSON('{\"page\": \"home\"}') AS payload) AS input",
            flags: &[],
            expected_names: names(&["''", "$2", "PAYLOAD:PAGE"]),
        },
        ColumnNameTestCase {
            description: "unaliased string labels keep doubled quotes and uppercase accented letters",
            sql: "SELECT 'it''s', 'café'",
            flags: &[],
            expected_names: names(&["'IT''S'", "'CAFÉ'"]),
        },
        ColumnNameTestCase {
            description: "the NULL cast wrapper preserves duplicate literal labels",
            sql: "SELECT NULL, null, DATE '2024-01-01', date '2024-01-01'",
            flags: &[],
            expected_names: names(&["NULL", "NULL", "DATE '2024-01-01'", "DATE '2024-01-01'"]),
        },
        ColumnNameTestCase {
            description: "an unrelated sort column leaves both labels intact",
            sql: "SELECT x, x FROM (SELECT 1 AS x, 2 AS y) AS input ORDER BY y",
            flags: &[],
            expected_names: names(&["X", "X"]),
        },
        ColumnNameTestCase {
            description: "a name repeated in the outermost query is kept twice, as Snowflake keeps it",
            sql: "SELECT x, x FROM (SELECT 1 AS x) AS input UNION ALL SELECT 2, 3",
            flags: &[],
            expected_names: names(&["X", "X"]),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_column_names(test_case.sql, test_case.flags),
            test_case.expected_names,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_avg_distinct_of_a_number_when_converting_then_it_refuses() {
    let test_cases = [ConvertTestCase {
        description: "AVG(DISTINCT) of a NUMBER, which Snowflake types NUMBER(25,5) for NUMBER(10,2), refuses",
        sql: "SELECT AVG(DISTINCT n) AS a FROM (SELECT 1.25 AS n) AS input",
        flags: &[],
        mention: "AVG(DISTINCT) of a NUMBER",
        expected_outcome: convert_outcome(1, false),
    }];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_unaliased_items_no_receipt_names_when_converting_then_each_refuses_with_sq0009() {
    let test_cases = [
        ConvertTestCase {
            description: "a path written with a space before its key refuses with SBL0009",
            sql: "SELECT v : a FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a call of a path, which no receipt names, refuses with SBL0009",
            sql: "SELECT UPPER(v:a) FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a nested path refuses with SBL0009",
            sql: "SELECT v:a.b FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a subscript by key refuses with SBL0009",
            sql: "SELECT v['a'] FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a path with a subscript by index refuses with SBL0009",
            sql: "SELECT v:a[0] FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a path from a quoted column refuses with SBL0009",
            sql: "SELECT \"V\":a FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a path from a qualified column refuses with SBL0009",
            sql: "SELECT input.v:a FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a path from a call refuses with SBL0009",
            sql: "SELECT PARSE_JSON('{}'):a FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a cast of a path refuses with SBL0009",
            sql: "SELECT v:a::STRING FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a scalar subquery refuses with SBL0009",
            sql: "SELECT (SELECT 1) FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "EXISTS refuses with SBL0009",
            sql: "SELECT EXISTS (SELECT 1) FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "IN refuses with SBL0009",
            sql: "SELECT n IN (1, 2) FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "BETWEEN refuses with SBL0009",
            sql: "SELECT n BETWEEN 1 AND 2 FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "LIKE refuses with SBL0009",
            sql: "SELECT g LIKE 'a%' FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "IS NOT DISTINCT FROM refuses with SBL0009",
            sql: "SELECT n IS NOT DISTINCT FROM 1 FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a window function refuses with SBL0009",
            sql: "SELECT ROW_NUMBER() OVER (ORDER BY n) FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "CURRENT_TIMESTAMP without parentheses, which no receipt names, refuses with SBL0009",
            sql: "SELECT CURRENT_TIMESTAMP FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "CURRENT_DATE( ) with a space, which no receipt names, refuses with SBL0009",
            sql: "SELECT CURRENT_DATE( ) FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a space before the parenthesis refuses with SBL0009",
            sql: "SELECT COUNT (*) FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a CRLF line break refuses with SBL0009",
            sql: "SELECT n\r\n+ 1 FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "text with a tab refuses with SBL0009",
            sql: "SELECT 'a\tb' FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a quoted identifier that is not upper case refuses with SBL0009",
            sql: "SELECT \"lc\" + 1 FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a letter that expands when upper-cased refuses with SBL0009",
            sql: "SELECT 'straße' FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "an escaped quote with a different spelling refuses with SBL0009",
            sql: "SELECT 'it\\'s' FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a DATE literal spelled with two spaces, which the tree cannot show, refuses with SBL0009",
            sql: "SELECT DATE  '2024-01-01' FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a line comment between DATE and its value refuses with SBL0009",
            sql: "SELECT DATE -- c\n'2024-01-01' FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a line comment inside the item refuses with SBL0009",
            sql: "SELECT n -- note\n+ 1 FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "an item across two line breaks refuses with SBL0009",
            sql: "SELECT n\n+\n1 FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: UNVERIFIED_NAME,
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a function no receipt names refuses with SBL0009 and suggests the exact alias",
            sql: "SELECT SIGN(n) FROM input",
            flags: &["--project", UNALIASED_PROJECT],
            mention: "add an alias, such as `AS \"SIGN(N)\"`",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "PIVOT cannot silently drop delimiters from a grouping name",
            sql: "SELECT * FROM (SELECT 3 AS \"SalesArea\", 'east' AS k, 9 AS amount) \
                  PIVOT(MAX(amount) FOR k IN ('east'))",
            flags: &[],
            mention: "PIVOT output spelling is uncertain",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a repeated name inside a subquery, which DuckDB renames, refuses",
            sql: "SELECT 1 AS one FROM (SELECT n, n FROM input)",
            flags: &["--project", UNALIASED_PROJECT],
            mention: "inside a subquery or CTE, where DuckDB renames the second column",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a repeated name in an ordered set operation, which the converted SQL wraps, refuses",
            sql: "SELECT n, n FROM input UNION ALL SELECT 1, 2 ORDER BY 1",
            flags: &["--project", UNALIASED_PROJECT],
            mention: "in a set operation the converted SQL wraps",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a star join repeating names beside a VARIANT, which the converted SQL wraps, refuses",
            sql: "SELECT * FROM input JOIN input AS t2 ON input.n = t2.n",
            flags: &["--project", UNALIASED_PROJECT],
            mention: "wraps the result to write VARIANT columns",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "ORDER BY a name two different items share, which no recording resolves, refuses",
            sql: "SELECT n AS a, g AS a FROM input ORDER BY a",
            flags: &["--project", UNALIASED_PROJECT],
            mention: "where ORDER BY, GROUP BY, HAVING or QUALIFY could read either column",
            expected_outcome: convert_outcome(1, false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_refused_result_name_when_converting_then_the_diagnostic_underlines_the_item() {
    let test_cases = [
        PlacedNameTestCase {
            description: "an unaliased string the parser keeps no range for is placed at the string",
            sql: "SELECT order_id, 'grüße' FROM orders",
            expected_text: concat!(
                "error[SBL0009]: This column needs an alias, because SQLBabel can't be sure of the name ",
                "Snowflake gives it\n --> <stdin>:1:18\n  |\n1 | SELECT order_id, 'grüße' FROM orders\n",
                "  |                  ^^^^^^^ Snowflake names this column after its full text, quotes and ",
                "path included\n  |\n  = help: add an alias, which names the column in both engines\n",
                "sqlbabel convert: refused, 1 refusal\n",
            ),
            expected_span: ("SBL0009", 17, 24),
        },
        PlacedNameTestCase {
            description: "a result name repeated in another case is placed at the repeating item",
            sql: "SELECT order_id, 1 AS \"order_id\" FROM orders",
            expected_text: concat!(
                "error[SBL0004]: SQLBabel doesn't know this name\n --> <stdin>:1:18\n  |\n",
                "1 | SELECT order_id, 1 AS \"order_id\" FROM orders\n",
                "  |                  ^^^^^^^^^^^^^^^ the result column name `order_id` repeats an ",
                "earlier result column's name in another case, which DuckDB treats as the same name\n",
                "  |\n  = help: give each result column its own alias, such as `SELECT 1 AS first, 1 AS second`\n",
                "sqlbabel convert: refused, 1 refusal\n",
            ),
            expected_span: ("SBL0004", 17, 32),
        },
        PlacedNameTestCase {
            description: "a name a clause could read twice is placed at the second column",
            sql: "SELECT order_id, order_id FROM orders ORDER BY 1",
            expected_text: concat!(
                "error[SBL0004]: SQLBabel doesn't know this name\n --> <stdin>:1:18\n  |\n",
                "1 | SELECT order_id, order_id FROM orders ORDER BY 1\n",
                "  |                  ^^^^^^^^ the result column name `ORDER_ID` repeats an earlier ",
                "result column's name where ORDER BY, GROUP BY, HAVING or QUALIFY could read either ",
                "column, which no recording shows; Snowflake keeps both names, so alias one of them\n",
                "  |\n  = help: give each result column its own alias, such as `SELECT 1 AS first, 1 AS second`\n",
                "sqlbabel convert: refused, 1 refusal\n",
            ),
            expected_span: ("SBL0004", 17, 25),
        },
    ];
    let flags = ["--no-config", "--project", INTEGER_ORDERS_PROJECT];
    for test_case in test_cases {
        let (_, stderr) = convert_streams(test_case.sql, &flags);
        assert_eq!(
            stderr.trim_start_matches("sqlbabel convert: converting…\n"),
            test_case.expected_text,
            "{}",
            test_case.description
        );
        let (json, _) = convert_streams(test_case.sql, &[&flags[..], &["--json"]].concat());
        let report: serde_json::Value = serde_json::from_str(&json).expect("a JSON report");
        let refusal = &report["refusals"][0];
        assert_eq!(
            (
                refusal["code"].as_str(),
                refusal["span"]["start"].as_u64(),
                refusal["span"]["end"].as_u64(),
            ),
            (
                Some(test_case.expected_span.0),
                Some(test_case.expected_span.1),
                Some(test_case.expected_span.2),
            ),
            "{}",
            test_case.description
        );
    }
}

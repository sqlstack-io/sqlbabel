//! Databricks queries reading common tables, subqueries, set operations and joins, and their grouping, filtering and paging clauses.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::models::{DatabricksType, Element};
use crate::databricks::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_a_query_reading_several_relations_when_converted_then_duckdb_reads_them_as_databricks_does()
 {
    let test_cases = [
        ConvertTestCase {
            description: "an ARRAY<STRUCT> column of a derived table, which LATERAL VIEW inline reads around it",
            query: "SELECT t.a AS r FROM (SELECT array(named_struct('a', x1, 'b', s)) AS pairs FROM input) d \
                    LATERAL VIEW inline(d.pairs) t AS a, b",
            expected_sql: &["AS \"d\" CROSS JOIN LATERAL", "unnest(\"pairs\")"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "an ARRAY<STRUCT> column of a common table, which LATERAL VIEW inline reads",
            query: ", t AS (SELECT array(named_struct('a', x1)) AS pairs FROM input) \
                    SELECT e.a AS r FROM t LATERAL VIEW inline(t.pairs) e AS a",
            expected_sql: &["unnest(\"pairs\")"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a common table built on the fixture keeps its columns' types",
            query: ", t AS (SELECT x1 + 1 AS y FROM input) SELECT y AS r FROM t",
            expected_sql: &[
                "\"t\" AS (SELECT (\"x1\" + 1) AS \"y\" FROM \"input\")",
                "SELECT \"y\" AS \"r\" FROM \"t\"",
            ],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "an aliased FROM subquery is a relation of its result columns",
            query: "SELECT q.r AS r FROM (SELECT s AS r FROM input) AS q",
            expected_sql: &["FROM (SELECT \"s\" AS \"r\" FROM \"input\") AS \"q\""],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "UNION ALL of blocks of one type keeps the left block's names, then orders its result",
            query: "SELECT x1 AS r FROM input UNION ALL SELECT x1 FROM input ORDER BY r",
            expected_sql: &[
                "(SELECT \"x1\" AS \"r\" FROM \"input\") UNION ALL (SELECT \"x1\" AS \"x1\" FROM \"input\") ORDER BY \"r\" ASC NULLS FIRST",
            ],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "MINUS is EXCEPT, which removes duplicates",
            query: "SELECT s AS r FROM input MINUS SELECT s FROM input WHERE x1 > 0",
            expected_sql: &[") EXCEPT (SELECT"],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "INTERSECT ALL keeps the smaller count of each row",
            query: "SELECT x1 AS r FROM input INTERSECT ALL SELECT x1 FROM input",
            expected_sql: &[") INTERSECT ALL (SELECT"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a common table's array column stays a DuckDB list; only the statement's result is written as Databricks's text",
            query: ", t AS (SELECT array(x1) AS a FROM input) SELECT a AS a, size(a) AS n FROM t",
            expected_sql: &["\"t\" AS (SELECT [\"x1\"] AS \"a\" FROM \"input\")"],
            expected_types: &[DatabricksType::Array(Element::Int), DatabricksType::Int],
        },
        ConvertTestCase {
            description: "LATERAL VIEW OUTER POSEXPLODE joins each row with its elements and positions, or one row of NULLs",
            query: ", t AS (SELECT ordinal, array(x1) AS a FROM input) SELECT ordinal, p, e FROM t LATERAL VIEW OUTER posexplode(a) tv AS p, e",
            expected_sql: &[
                "FROM \"t\" LEFT JOIN LATERAL (SELECT CAST(unnest(range(len(\"t\".\"a\"))) AS INTEGER) AS \"p\", unnest(\"t\".\"a\") AS \"e\") AS \"tv\" ON TRUE",
            ],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::Int,
                DatabricksType::Int,
            ],
        },
        ConvertTestCase {
            description: "EXPLODE of a map in a LATERAL VIEW names its columns key and value",
            query: ", t AS (SELECT map(s, x1) AS m FROM input) SELECT key, value FROM t LATERAL VIEW explode(m) kv",
            expected_sql: &[
                "CROSS JOIN LATERAL (SELECT unnest(map_keys(\"t\".\"m\")) AS \"key\", unnest(map_values(\"t\".\"m\")) AS \"value\") AS \"kv\"",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a SELECT list EXPLODE_OUTER joins each row it reads, its elements ordered by position within one row",
            query: "SELECT explode_outer(array(x1)) AS r, s FROM input ORDER BY ordinal",
            expected_sql: &[
                "FROM \"input\" LEFT JOIN LATERAL (SELECT unnest([\"x1\"]) AS \"r\", generate_subscripts([\"x1\"], 1) AS \"__position\") AS \"__select_generator\" ON TRUE",
                "ORDER BY \"ordinal\" ASC NULLS FIRST, \"__select_generator\".\"__position\" ASC",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::String],
        },
        ConvertTestCase {
            description: "STACK without FROM fills its rows column by column and its last row with NULL",
            query: "SELECT stack(2, 1, 2, 3) AS (a, b)",
            expected_sql: &[
                "FROM (SELECT unnest([1, 3]) AS \"a\", unnest([2, CAST(NULL AS INTEGER)]) AS \"b\", unnest(range(2)) AS \"__position\") AS \"__select_generator\"",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "JSON_TUPLE in a SELECT list returns one row per row it reads, NULL for text that opens no object",
            query: "SELECT json_tuple(s, 'a', 'b') FROM input",
            expected_sql: &[
                "CROSS JOIN LATERAL (SELECT (CASE WHEN \"s\" IS NULL OR regexp_full_match(\"s\",",
                "AS \"c0\", (CASE WHEN",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::String],
        },
        ConvertTestCase {
            description: "RANGE in FROM returns BIGINT ids up to, not including, its end",
            query: "SELECT r.id AS id FROM range(1, 7, 2) AS r",
            expected_sql: &[
                "FROM (SELECT CAST(unnest(range(1, 7, 2)) AS BIGINT) AS \"id\") AS \"r\"",
            ],
            expected_types: &[DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "an inner join reads every column qualified by its relation",
            query: ", u AS (SELECT ordinal AS k, s AS t FROM input) SELECT input.x1 AS a, t AS b FROM input JOIN u ON ordinal = u.k",
            expected_sql: &[
                "SELECT \"input\".\"x1\" AS \"a\", \"u\".\"t\" AS \"b\"",
                "FROM \"input\" INNER JOIN \"u\" ON (\"input\".\"ordinal\" = \"u\".\"k\")",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::String],
        },
        ConvertTestCase {
            description: "* of a FULL join USING a key returns the merged key first, then each side's other columns",
            query: ", w AS (SELECT ordinal, s AS t FROM input) SELECT * FROM input FULL OUTER JOIN w USING (ordinal)",
            expected_sql: &[
                "SELECT COALESCE(\"input\".\"ordinal\", \"w\".\"ordinal\") AS \"ordinal\", \"input\".\"x1\" AS \"x1\", \"input\".\"s\" AS \"s\", \"w\".\"t\" AS \"t\"",
                "FULL JOIN \"w\" ON (\"input\".\"ordinal\" = \"w\".\"ordinal\")",
            ],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::Int,
                DatabricksType::String,
                DatabricksType::String,
            ],
        },
        ConvertTestCase {
            description: "a RIGHT join's USING key read unqualified is the right relation's",
            query: ", w AS (SELECT ordinal FROM input) SELECT ordinal AS r, input.ordinal AS l FROM input RIGHT JOIN w USING (ordinal)",
            expected_sql: &["SELECT \"w\".\"ordinal\" AS \"r\", \"input\".\"ordinal\" AS \"l\""],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a NATURAL join keys on the columns both sides name, in the left side's order",
            query: ", w AS (SELECT x1 AS y, s FROM input) SELECT * FROM input NATURAL JOIN w",
            expected_sql: &[
                "SELECT \"input\".\"s\" AS \"s\", \"input\".\"ordinal\" AS \"ordinal\", \"input\".\"x1\" AS \"x1\", \"w\".\"y\" AS \"y\"",
                "INNER JOIN \"w\" ON (\"input\".\"s\" = \"w\".\"s\")",
            ],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::Int,
                DatabricksType::Int,
                DatabricksType::Int,
            ],
        },
        ConvertTestCase {
            description: "a LEFT ANTI join keeps only the left relation's columns",
            query: ", u AS (SELECT ordinal AS k, s AS t FROM input) SELECT * FROM input LEFT ANTI JOIN u ON input.ordinal = u.k",
            expected_sql: &["FROM \"input\" ANTI JOIN \"u\" ON"],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::Int,
                DatabricksType::String,
            ],
        },
        ConvertTestCase {
            description: "a comma between relations is a cross join, here of one table under two aliases",
            query: "SELECT a.x1 AS l, b.x1 AS r FROM input AS a, input AS b",
            expected_sql: &["FROM \"input\" AS \"a\" CROSS JOIN \"input\" AS \"b\""],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<DatabricksType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_a_query_clause_no_rule_reads_as_databricks_does_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "an ARRAY<STRUCT> result column with a DECIMAL field, which no rule writes as Databricks returns it",
            query: "SELECT array(named_struct('a', CAST(x1 AS DECIMAL(5,2)))) AS r FROM input",
            expected_reason: "no rule writes the ARRAY<STRUCT<a: DECIMAL(5,2)>> result column `r`",
        },
        RefuseTestCase {
            description: "an ARRAY<STRUCT> column of a derived table with DISTINCT, which compares it",
            query: "SELECT 1 AS r FROM (SELECT DISTINCT array(named_struct('a', CAST(x1 AS DECIMAL(5,2)))) AS pairs FROM input) d",
            expected_reason: "no rule compares the ARRAY<STRUCT<a: DECIMAL(5,2)>> column `pairs` for DISTINCT",
        },
        RefuseTestCase {
            description: "an ARRAY<STRUCT> column of a set operation's branch in a derived table",
            query: "SELECT 1 AS r FROM (SELECT array(named_struct('a', CAST(x1 AS DECIMAL(5,2)))) AS pairs FROM input \
                    UNION ALL SELECT array(named_struct('a', CAST(x1 AS DECIMAL(5,2)))) AS pairs FROM input) d",
            expected_reason: "no rule writes the ARRAY<STRUCT<a: DECIMAL(5,2)>> result column `pairs`",
        },
        RefuseTestCase {
            description: "an unqualified name both joined relations have",
            query: ", w AS (SELECT s FROM input) SELECT s FROM input JOIN w ON input.ordinal = 1",
            expected_reason: "`s` names several columns the query reads",
        },
        RefuseTestCase {
            description: "one relation read twice under one name",
            query: "SELECT input.x1 AS r FROM input JOIN input ON true",
            expected_reason: "the query reads two relations called `input`",
        },
        RefuseTestCase {
            description: "a column of the relation a LEFT SEMI join only filters by",
            query: ", u AS (SELECT ordinal AS k, s AS t FROM input) SELECT u.k FROM input LEFT SEMI JOIN u ON input.ordinal = u.k",
            expected_reason: "`u.k` names no relation the query reads",
        },
        RefuseTestCase {
            description: "a table alias naming fewer columns than its relation has",
            query: "SELECT q.a FROM input AS q (o, a)",
            expected_reason: "no rule shows how Databricks names `input`'s columns by a list of another length",
        },
        RefuseTestCase {
            description: "a USING key of two types, which Databricks would widen",
            query: ", w AS (SELECT s AS ordinal FROM input) SELECT * FROM input JOIN w USING (ordinal)",
            expected_reason: "no rule joins a INT key with a STRING key",
        },
        RefuseTestCase {
            description: "an outer join without a condition",
            query: ", u AS (SELECT ordinal AS k, s AS t FROM input) SELECT * FROM input LEFT JOIN u",
            expected_reason: "without one condition",
        },
        RefuseTestCase {
            description: "a join nested in a FROM list, which the parser keeps as one joined relation",
            query: ", u AS (SELECT ordinal AS k, s AS t FROM input) SELECT * FROM input AS a, input AS b JOIN u ON u.k = b.ordinal",
            expected_reason: "no rule reads FROM a joined_table",
        },
        RefuseTestCase {
            description: "GROUP BY ALL of a literal output, which DuckDB would read as a position",
            query: "SELECT 1 AS one, count(*) AS n FROM input GROUP BY ALL",
            expected_reason: "no rule converts a literal in group_by",
        },
        RefuseTestCase {
            description: "a DECIMAL cast to BIGINT whose whole part BIGINT may not hold",
            query: "SELECT CAST(CAST(x1 AS DECIMAL(20, 1)) AS BIGINT) AS r FROM input",
            expected_reason: "no rule shows DuckDB casts",
        },
        RefuseTestCase {
            description: "GROUP BY a position past the outputs, which Databricks rejects",
            query: "SELECT s, count(*) AS n FROM input GROUP BY 3",
            expected_reason: "position 3 is outside the 2 columns the query returns",
        },
        RefuseTestCase {
            description: "GROUP BY the position of an aggregate, which Databricks rejects",
            query: "SELECT s, count(*) AS n FROM input GROUP BY 1, 2",
            expected_reason: "position 2 names an aggregate",
        },
        RefuseTestCase {
            description: "FILTER on FIRST, which counts the NULLs the filter would add",
            query: "SELECT first(x1) FILTER (WHERE x1 > 0) AS r FROM input",
            expected_reason: "no rule converts FILTER on FIRST",
        },
        RefuseTestCase {
            description: "* EXCEPT of a name no column has",
            query: "SELECT * EXCEPT (y) FROM input",
            expected_reason: "`y` in * EXCEPT names no one column",
        },
        RefuseTestCase {
            description: "a LATERAL VIEW naming more columns than its generator returns",
            query: ", t AS (SELECT array(x1) AS a FROM input) SELECT e FROM t LATERAL VIEW explode(a) tv AS e, f",
            expected_reason: "EXPLODE returns 1 columns, not the 2 named",
        },
        RefuseTestCase {
            description: "an _OUTER generator read as a table, which returns a row of NULLs for no elements",
            query: "SELECT * FROM explode_outer(array(1))",
            expected_reason: "an _OUTER generator read as a table",
        },
        RefuseTestCase {
            description: "IDENTIFIER of a column value, which only Databricks resolves when it runs",
            query: "SELECT IDENTIFIER(s) AS r FROM input",
            expected_reason: "IDENTIFIER of anything but a column's name",
        },
        RefuseTestCase {
            description: "UNPIVOT of columns of two types, which Databricks would widen",
            query: "SELECT * FROM input UNPIVOT (v FOR n IN (x1, s))",
            expected_reason: "columns of several types",
        },
        RefuseTestCase {
            description: "RANGE in a LATERAL VIEW, a table function Databricks reads as no generator",
            query: "SELECT x FROM input LATERAL VIEW range(3) v AS x",
            expected_reason: "no rule converts RANGE in a LATERAL VIEW",
        },
        RefuseTestCase {
            description: "RANGE_OUTER in a LATERAL VIEW, which Databricks has no function for",
            query: "SELECT x FROM input LATERAL VIEW range_outer(3) v AS x",
            expected_reason: "no rule converts RANGE in a LATERAL VIEW",
        },
        RefuseTestCase {
            description: "a NATURAL anti join, which returns the left rows without a match",
            query: ", w AS (SELECT x1, s FROM input) SELECT * FROM input NATURAL LEFT ANTI JOIN w",
            expected_reason: "no rule converts a NaturalAnti join",
        },
        RefuseTestCase {
            description: "a NATURAL semi join, which returns each matched left row once",
            query: ", w AS (SELECT x1, s FROM input) SELECT * FROM input NATURAL LEFT SEMI JOIN w",
            expected_reason: "no rule converts a NaturalSemi join",
        },
        RefuseTestCase {
            description: "a PIVOT of an aggregate that is no number, which Databricks gives its own empty result in a group without the value",
            query: ", t AS (SELECT ordinal, x1, s FROM input) SELECT * FROM t PIVOT (collect_list(x1) FOR s IN ('a', 'b'))",
            expected_reason: "a PIVOT of an aggregate that is no number or BOOLEAN",
        },
        RefuseTestCase {
            description: "a PIVOT of a number and a STRING aggregate, where even the number's empty result is its own",
            query: ", t AS (SELECT ordinal, x1, s FROM input) SELECT * FROM t PIVOT (count(x1) AS c, max(s) AS m FOR s IN ('a', 'b'))",
            expected_reason: "a PIVOT of an aggregate that is no number or BOOLEAN",
        },
        RefuseTestCase {
            description: "a PIVOT value of another type than its column",
            query: "SELECT * FROM input PIVOT (sum(x1) FOR s IN (1))",
            expected_reason: "no string or integer literal of the column's type",
        },
        RefuseTestCase {
            description: "a subscript of an INT-keyed map by a STRING, which Databricks would cast",
            query: ", t AS (SELECT map(x1, s) AS m FROM input) SELECT m['1'] AS r FROM t",
            expected_reason: "no rule converts a subscript of a MAP<INT, STRING> by a STRING",
        },
        RefuseTestCase {
            description: "SORT BY with LIMIT, whose rows a per-partition sort chooses",
            query: "SELECT x1 AS r FROM input SORT BY x1 LIMIT 1",
            expected_reason: "no rule converts SORT BY with LIMIT or OFFSET",
        },
        RefuseTestCase {
            description: "a hint no rule shows leaving the result alone",
            query: "SELECT /*+ FOO(input) */ x1 AS r FROM input",
            expected_reason: "the hint `FOO`",
        },
        RefuseTestCase {
            description: "ORDER BY ALL where ALL is also a column, which Databricks may read as either",
            query: ", t AS (SELECT x1 AS all FROM input) SELECT all FROM t ORDER BY ALL",
            expected_reason: "ALL",
        },
        RefuseTestCase {
            description: "a LATERAL subquery reading a relation, whose correlation no rule shows",
            query: "SELECT a.ordinal, l.y FROM input AS a, LATERAL (SELECT a.x1 AS y FROM input) AS l",
            expected_reason: "no rule handles `from` set on select",
        },
        RefuseTestCase {
            description: "a LATERAL subquery output without AS, whose name no rule shows",
            query: "SELECT a.ordinal FROM input AS a, LATERAL (SELECT a.x1 * 10) AS l",
            expected_reason: "written without AS",
        },
        RefuseTestCase {
            description: "a relation after a LATERAL one in a FROM list",
            query: "SELECT a.ordinal FROM input AS a, LATERAL explode(array(a.x1)) AS e(v), input AS b",
            expected_reason: "after a LATERAL one",
        },
        RefuseTestCase {
            description: "a Hive GROUP BY key outside its GROUPING SETS, which Databricks returns as NULL",
            query: "SELECT s, count(*) AS n FROM input GROUP BY s, x1 GROUPING SETS (s)",
            expected_reason: "a GROUP BY key outside its GROUPING SETS",
        },
        RefuseTestCase {
            description: "DECODE of a key of another type than the value, or INT columns as results",
            query: "SELECT decode(x1, 'a', 1) AS r, decode(x1, 1, x1) AS c FROM input",
            expected_reason: "no rule converts DECODE of (INT, STRING, INT)",
        },
        RefuseTestCase {
            description: "DECODE of integer results with a default, which Databricks types INT, not the BIGINT it gives without one",
            query: "SELECT decode(s, 'a', 1, 'b', 2, 0) AS r FROM input",
            expected_reason: "no rule converts DECODE of (STRING, STRING, INT, STRING, INT, INT)",
        },
        RefuseTestCase {
            description: "a RANGE frame with an offset over a SMALLINT key, which Databricks adds in SMALLINT and DuckDB in INTEGER",
            query: "SELECT sum(x1) OVER (ORDER BY CAST(x1 AS SMALLINT) RANGE BETWEEN 1 PRECEDING AND CURRENT ROW) AS r FROM input",
            expected_reason: "over a frame other than",
        },
        RefuseTestCase {
            description: "NOT of NOT IN a subquery, which no recording shows",
            query: "SELECT NOT (x1 NOT IN (SELECT y FROM VALUES (1) AS t(y))) AS r FROM input",
            expected_reason: "NOT of NOT IN a subquery",
        },
        RefuseTestCase {
            description: "a RANGE frame with a literal offset over a STRING key, even of 0",
            query: "SELECT sum(x1) OVER (ORDER BY s RANGE BETWEEN 0 PRECEDING AND CURRENT ROW) AS r FROM input",
            expected_reason: "over a frame other than",
        },
        RefuseTestCase {
            description: "a RANGE frame with a literal offset over two keys",
            query: "SELECT count(x1) OVER (ORDER BY x1, ordinal RANGE BETWEEN 1 PRECEDING AND CURRENT ROW) AS r FROM input",
            expected_reason: "over a frame other than",
        },
        RefuseTestCase {
            description: "ORDER BY under a collation other than UTF8_BINARY or UTF8_LCASE",
            query: "SELECT s FROM input ORDER BY s COLLATE UNICODE_CI",
            expected_reason: "no rule orders by the collation UNICODE_CI",
        },
        RefuseTestCase {
            description: "a comparison under a collation other than UTF8_BINARY",
            query: "SELECT x1 FROM input WHERE s COLLATE UTF8_LCASE = 'a'",
            expected_reason: "no rule compares under the collation UTF8_LCASE",
        },
        RefuseTestCase {
            description: "a value under a collation other than UTF8_BINARY, which Databricks types with the collation",
            query: "SELECT s COLLATE UNICODE AS c FROM input",
            expected_reason: "which Databricks types STRING COLLATE UNICODE",
        },
        RefuseTestCase {
            description: "an order under UNICODE, which follows ICU's root order rather than the bytes",
            query: "SELECT x1 FROM input WHERE s COLLATE UNICODE < 'a'",
            expected_reason: "no rule converts lt under the collation UNICODE",
        },
        RefuseTestCase {
            description: "ORDER BY an INT under a collation",
            query: "SELECT x1 FROM input ORDER BY x1 COLLATE UTF8_LCASE",
            expected_reason: "no rule gives a INT a collation",
        },
        RefuseTestCase {
            description: "a comparison of a CAST to STRING COLLATE UTF8_LCASE, which Databricks compares by lower case",
            query: "SELECT CAST(s AS STRING COLLATE UTF8_LCASE) = 'A' AS e FROM input",
            expected_reason: "a string type written with a collation",
        },
        RefuseTestCase {
            description: "a CAST to a collated string under a collation other than UTF8_BINARY",
            query: "SELECT CAST(s AS STRING COLLATE UNICODE) AS c FROM input",
            expected_reason: "a string type written with a collation",
        },
        RefuseTestCase {
            description: "binary collation does not make a sized VARCHAR a plain STRING",
            query: "SELECT CAST(s AS VARCHAR(10) COLLATE UTF8_BINARY) AS c FROM input",
            expected_reason: "a string type written with a collation",
        },
        RefuseTestCase {
            description: "a fixed width CHAR with a case-insensitive collation",
            query: "SELECT CAST(s AS CHAR(3) COLLATE UTF8_LCASE) AS c FROM input",
            expected_reason: "a string type written with a collation",
        },
        RefuseTestCase {
            description: "a TRY_CAST to a collated string",
            query: "SELECT try_cast(x1 AS STRING COLLATE UTF8_LCASE) AS c FROM input",
            expected_reason: "a string type written with a collation",
        },
        RefuseTestCase {
            description: "a :: cast to a collated string",
            query: "SELECT s::STRING COLLATE UTF8_LCASE = 'A' AS e FROM input",
            expected_reason: "a string type written with a collation",
        },
        RefuseTestCase {
            description: "a CAST to a map of collated string values",
            query: "SELECT CAST(map('k', s) AS MAP<STRING, STRING COLLATE UTF8_LCASE>) AS c FROM input",
            expected_reason: "a string type written with a collation",
        },
        RefuseTestCase {
            description: "a CAST to an array of collated strings",
            query: "SELECT CAST(array(s) AS ARRAY<STRING COLLATE UTF8_LCASE>) AS c FROM input",
            expected_reason: "a string type written with a collation",
        },
    ];
    for test_case in test_cases {
        let reason = analyze(&format!("{FIXTURE}{}", test_case.query))
            .expect_err(test_case.description)
            .reason;
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_grouping_filtering_or_paging_clauses_when_converted_then_duckdb_reads_the_same_rows() {
    let test_cases = [
        ConvertTestCase {
            description: "DECODE matches a NULL key to a NULL value, and returns integer literal results as BIGINT",
            query: "SELECT decode(x1, NULL, 'null', 1, 'one', 'other') AS r, decode(s, 'a', 1, 'b', 2) AS n FROM input",
            expected_sql: &[
                "(CASE WHEN \"x1\" IS NOT DISTINCT FROM NULL THEN 'null' WHEN \"x1\" IS NOT DISTINCT FROM 1 THEN 'one' ELSE 'other' END) AS \"r\"",
                "WHEN \"s\" IS NOT DISTINCT FROM 'a' THEN CAST(1 AS BIGINT)",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "NOT IN a subquery and NOT of IN one read a NULL answer as FALSE, in the select list and in a filter",
            query: "SELECT x1 NOT IN (SELECT y FROM VALUES (1), (NULL) AS t(y)) AS r FROM input WHERE NOT (x1 IN (SELECT y FROM VALUES (2) AS t(y)))",
            expected_sql: &[
                "SELECT coalesce(\"x1\" NOT IN (SELECT",
                "WHERE coalesce(\"x1\" NOT IN (SELECT",
            ],
            expected_types: &[DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "equality under UNICODE compares both sides byte by byte, raising for a character outside printable ASCII and the Latin-1 letters",
            query: "SELECT s COLLATE UNICODE = s AS e FROM input",
            expected_sql: &[
                "(CASE WHEN regexp_matches(\"s\", '[^\\x{20}-\\x{7e}\\x{c0}-\\x{d6}\\x{d8}-\\x{f6}\\x{f8}-\\x{ff}]') THEN CAST(error(",
                "ELSE \"s\" END) = (CASE WHEN",
            ],
            expected_types: &[DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "a value under UTF8_BINARY, the collation every string has, is the string, typed with the collation as Databricks records it",
            query: "SELECT s COLLATE UTF8_BINARY AS c FROM input",
            expected_sql: &["SELECT \"s\" AS \"c\""],
            expected_types: &[DatabricksType::BinaryString],
        },
        ConvertTestCase {
            description: "a CAST to STRING COLLATE UTF8_BINARY is the cast to STRING, typed with the collation as COLLATE UTF8_BINARY is",
            query: "SELECT CAST(x1 AS STRING COLLATE utf8_binary) AS c, CAST(s AS STRING COLLATE UTF8_BINARY) = 'a' AS e FROM input",
            expected_sql: &[
                "CAST(\"x1\" AS VARCHAR) AS \"c\"",
                "(CAST(\"s\" AS VARCHAR) = 'a') AS \"e\"",
            ],
            expected_types: &[DatabricksType::BinaryString, DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "a comparison under UTF8_BINARY compares the strings byte by byte, either side",
            query: "SELECT s COLLATE utf8_binary = 'a' AS e, 'B' > s COLLATE UTF8_BINARY AS g FROM input",
            expected_sql: &["SELECT (\"s\" = 'a') AS \"e\", ('B' > \"s\") AS \"g\""],
            expected_types: &[DatabricksType::Boolean, DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "ORDER BY under UTF8_LCASE orders by the lower case Spark gives each code point, and UTF8_BINARY by the string",
            query: "SELECT s FROM input ORDER BY s COLLATE utf8_lcase DESC, lower(s) COLLATE UTF8_BINARY",
            expected_sql: &[
                "ORDER BY (CASE WHEN regexp_matches(replace(replace(\"s\", '\u{130}', 'i\u{307}'), '\u{3c2}', '\u{3c3}'), ",
                "ELSE lower(replace(replace(\"s\", '\u{130}', 'i\u{307}'), '\u{3c2}', '\u{3c3}')) END) DESC NULLS LAST, (CASE WHEN regexp_matches(\"s\", ",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "a RANGE frame with offsets over one integer key keeps them, descending too",
            query: "SELECT count(x1) OVER (ORDER BY x1 RANGE BETWEEN 1 PRECEDING AND 1 FOLLOWING) AS r, \
                    first_value(x1) OVER (ORDER BY x1 DESC RANGE BETWEEN 2 PRECEDING AND CURRENT ROW) AS f FROM input",
            expected_sql: &[
                "count(\"x1\") OVER (ORDER BY \"x1\" ASC NULLS FIRST RANGE BETWEEN 1 PRECEDING AND 1 FOLLOWING) AS \"r\"",
                "first_value(\"x1\") OVER (ORDER BY \"x1\" DESC NULLS LAST RANGE BETWEEN 2 PRECEDING AND CURRENT ROW) AS \"f\"",
            ],
            expected_types: &[DatabricksType::BigInt, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "OFFSET skips rows after the ORDER BY and LIMIT",
            query: "SELECT x1 AS r FROM input ORDER BY ordinal LIMIT 1 OFFSET 1",
            expected_sql: &["ORDER BY \"ordinal\" ASC NULLS FIRST LIMIT 1 OFFSET 1"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "ORDER BY a position orders by that output, here descending",
            query: "SELECT s, x1 AS r FROM input ORDER BY 2 DESC",
            expected_sql: &["ORDER BY 2 DESC NULLS LAST"],
            expected_types: &[DatabricksType::String, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "ORDER BY ALL orders by every output in turn, by position",
            query: "SELECT s, x1 AS r FROM input ORDER BY ALL DESC",
            expected_sql: &["ORDER BY 1 DESC NULLS LAST, 2 DESC NULLS LAST"],
            expected_types: &[DatabricksType::String, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a LATERAL generator in a FROM list pairs each row with the rows it returns for that row",
            query: "SELECT a.ordinal, e.v FROM input AS a, LATERAL explode(array(a.x1, a.x1 + 1)) AS e(v)",
            expected_sql: &[
                "FROM \"input\" AS \"a\" CROSS JOIN LATERAL (SELECT unnest([\"x1\", (\"x1\" + 1)]) AS \"v\") AS \"e\"",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a LATERAL subquery without FROM gives each row the one row its expressions make of it",
            query: "SELECT a.ordinal, l.y FROM input AS a, LATERAL (SELECT a.x1 * 10 AS y) AS l",
            expected_sql: &[
                "FROM \"input\" AS \"a\" CROSS JOIN LATERAL (SELECT (\"x1\" * 10) AS \"y\") AS \"l\"",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "GROUP BY ALL groups by every output holding no aggregate",
            query: "SELECT s, x1 + 1 AS y, count(*) AS n FROM input GROUP BY ALL",
            expected_sql: &["GROUP BY \"s\", (\"x1\" + 1)"],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::Int,
                DatabricksType::BigInt,
            ],
        },
        ConvertTestCase {
            description: "an integer GROUP BY key names the output at that position",
            query: "SELECT s, x1 + 1 AS y, count(*) AS n FROM input GROUP BY 2, 1",
            expected_sql: &["GROUP BY (\"x1\" + 1), \"s\""],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::Int,
                DatabricksType::BigInt,
            ],
        },
        ConvertTestCase {
            description: "GROUP BY ALL leaves out PERCENTILE and MAX_BY, which are aggregates a rule of their own converts",
            query: "SELECT s, percentile(x1, 0.5) AS p, max_by(s, x1) AS m FROM input GROUP BY ALL ORDER BY s",
            expected_sql: &["GROUP BY \"s\" ORDER BY"],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::Double,
                DatabricksType::String,
            ],
        },
        ConvertTestCase {
            description: "GROUP BY ALL over aggregates only is a global aggregate",
            query: "SELECT count(*) AS n FROM input GROUP BY ALL HAVING count(*) > 0",
            expected_sql: &["count(*) AS \"n\" FROM \"input\" HAVING"],
            expected_types: &[DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "ROLLUP is its prefixes, written out as grouping sets",
            query: "SELECT s, x1, count(*) AS n FROM input GROUP BY ROLLUP (s, x1)",
            expected_sql: &["GROUP BY GROUPING SETS ((\"s\", \"x1\"), (\"s\"), ())"],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::Int,
                DatabricksType::BigInt,
            ],
        },
        ConvertTestCase {
            description: "GROUPING SETS keeps each set, the empty one too",
            query: "SELECT s, count(*) AS n FROM input GROUP BY GROUPING SETS ((s), x1, ())",
            expected_sql: &["GROUP BY GROUPING SETS ((\"s\"), (\"x1\"), ())"],
            expected_types: &[DatabricksType::String, DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "a CUBE beside a key keeps the key in every set, and a CUBE nested in GROUPING SETS is stripped to its sets",
            query: "SELECT s, count(*) AS n FROM input GROUP BY s, CUBE (x1), GROUPING SETS (CUBE (ordinal), (ordinal, x1))",
            expected_sql: &[
                "GROUP BY \"s\", GROUPING SETS ((\"x1\"), ()), GROUPING SETS ((\"ordinal\"), (), (\"ordinal\", \"x1\"))",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "Hive's GROUP BY keys GROUPING SETS groups by the sets alone",
            query: "SELECT s, count(*) AS n FROM input GROUP BY s, x1 GROUPING SETS ((s, x1), s, ())",
            expected_sql: &["GROUP BY GROUPING SETS ((\"s\", \"x1\"), (\"s\"), ())"],
            expected_types: &[DatabricksType::String, DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "WITH ROLLUP is ROLLUP of the keys",
            query: "SELECT s, count(*) AS n FROM input GROUP BY s WITH ROLLUP",
            expected_sql: &["GROUP BY GROUPING SETS ((\"s\"), ())"],
            expected_types: &[DatabricksType::String, DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "FILTER nulls the argument of the rows it drops, which every converted aggregate skips",
            query: "SELECT count(*) FILTER (WHERE x1 > 0) AS n, sum(x1) FILTER (WHERE s = 'a') AS t FROM input",
            expected_sql: &[
                "count(*) FILTER (WHERE (\"x1\" > 0)) AS \"n\"",
                "sum((CASE WHEN (\"s\" = 'a') THEN \"x1\" END))",
            ],
            expected_types: &[DatabricksType::BigInt, DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "DISTRIBUTE BY, SORT BY and hints say how Databricks partitions, not which rows it returns",
            query: "SELECT /*+ REPARTITION(2) */ x1 AS r FROM input DISTRIBUTE BY s SORT BY x1 DESC",
            expected_sql: &["SELECT \"x1\" AS \"r\" FROM \"input\""],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "PIVOT is each listed value's aggregate, filtered to its rows, NULL in a group without them, and grouped by the other columns",
            query: ", t AS (SELECT ordinal, x1, s FROM input) SELECT * FROM t PIVOT (count(*) AS n, sum(x1) AS t FOR s IN ('a' AS a, 'b'))",
            expected_sql: &[
                "CASE WHEN (count(*) FILTER (WHERE (\"s\" = 'a')) > CAST(0 AS BIGINT)) THEN count(*) FILTER (WHERE (\"s\" = 'a')) END AS \"a_n\"",
                "THEN CAST(sum((CASE WHEN (\"s\" = 'b') THEN \"x1\" END)) AS BIGINT) END AS \"b_t\"",
                "GROUP BY \"ordinal\"",
            ],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::BigInt,
                DatabricksType::BigInt,
                DatabricksType::BigInt,
                DatabricksType::BigInt,
            ],
        },
        ConvertTestCase {
            description: "UNPIVOT is a UNION ALL of its columns, dropping NULL values unless INCLUDE NULLS",
            query: ", t AS (SELECT ordinal, x1, x1 * 2 AS y FROM input) SELECT * FROM t UNPIVOT (v FOR n IN (x1, y AS dbl))",
            expected_sql: &[
                "SELECT \"ordinal\", 'x1' AS \"n\", \"x1\" AS \"v\" FROM \"t\" WHERE \"x1\" IS NOT NULL UNION ALL SELECT \"ordinal\", 'dbl' AS \"n\"",
            ],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::String,
                DatabricksType::Int,
            ],
        },
        ConvertTestCase {
            description: "FROM VALUES types each column as the rows' common type, unnamed columns as col1, col2",
            query: "SELECT col1 AS n, col2 AS t FROM VALUES (1, 'a'), (2, NULL)",
            expected_sql: &[
                "FROM (VALUES (1, 'a'), (2, CAST(NULL AS VARCHAR))) AS \"values\"(\"col1\", \"col2\")",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::String],
        },
        ConvertTestCase {
            description: "pipe operators read the previous step as a subquery, unaliased steps under Databricks's generated name",
            query: "FROM input |> SELECT x1 |> WHERE x1 > 0",
            expected_sql: &[
                "FROM (SELECT \"x1\" AS \"x1\" FROM \"input\") AS \"__auto_generated_subquery_name\" WHERE",
            ],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a DECIMAL cast to BIGINT truncates toward zero where DuckDB would round",
            query: "SELECT CAST(CAST(x1 AS DECIMAL(10, 2)) AS BIGINT) AS r FROM input",
            expected_sql: &["CAST(trunc(CAST(\"x1\" AS DECIMAL(10, 2))) AS BIGINT)"],
            expected_types: &[DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "a pipeline starting TABLE a relation reads every column of it",
            query: "SELECT x1 FROM (TABLE input |> WHERE x1 > 0) AS q",
            expected_sql: &["FROM \"input\" WHERE (\"x1\" > 0)) AS \"q\""],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a pipe join after a LATERAL VIEW joins the exploded rows, so unmatched right rows keep NULLs",
            query: ", t AS (SELECT ordinal, array(x1) AS a FROM input), u AS (SELECT ordinal AS uid FROM input) FROM t LATERAL VIEW explode(a) v AS e |> RIGHT JOIN u ON ordinal = uid |> SELECT uid, e",
            expected_sql: &[
                "FROM (SELECT \"t\".\"ordinal\" AS \"ordinal\", \"t\".\"a\" AS \"a\", \"v\".\"e\" AS \"e\" FROM \"t\" CROSS JOIN LATERAL (SELECT unnest(\"t\".\"a\") AS \"e\") AS \"v\") AS \"__auto_generated_subquery_name\" RIGHT JOIN \"u\"",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "IDENTIFIER of a string literal names the column or table it spells",
            query: "SELECT IDENTIFIER('x1') AS a, IDENTIFIER('input.`s`') AS b FROM IDENTIFIER('input')",
            expected_sql: &["SELECT \"x1\" AS \"a\", \"s\" AS \"b\" FROM \"input\""],
            expected_types: &[DatabricksType::Int, DatabricksType::String],
        },
        ConvertTestCase {
            description: "IDENTIFIER of `||` or CONCAT of string literals names what the joined text spells",
            query: "SELECT IDENTIFIER('x' || '1') AS a, IDENTIFIER(concat('inp', 'ut.', '`s`')) AS b FROM IDENTIFIER(concat('in', 'put'))",
            expected_sql: &["SELECT \"x1\" AS \"a\", \"s\" AS \"b\" FROM \"input\""],
            expected_types: &[DatabricksType::Int, DatabricksType::String],
        },
        ConvertTestCase {
            description: "a subscript counts an array from 0, raising past either end, and reads a map's key or NULL",
            query: ", t AS (SELECT array(x1) AS a, map(s, x1) AS m FROM input) SELECT a[0] AS e, m['a'] AS v FROM t",
            expected_sql: &[
                "WHEN 0 < 0 OR 0 >= len(\"a\") THEN error('argument rejected: the index is outside the array') ELSE list_extract(\"a\", 0 + 1) END",
                "map_extract_value(\"m\", 'a')",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "* EXCEPT drops the columns it names, compared without case",
            query: "SELECT * EXCEPT (X1) FROM input",
            expected_sql: &["SELECT \"ordinal\" AS \"ordinal\", \"s\" AS \"s\" FROM"],
            expected_types: &[DatabricksType::Int, DatabricksType::String],
        },
        ConvertTestCase {
            description: "a qualified * returns its relation's columns only, read qualified, less those EXCEPT names",
            query: "SELECT b.* EXCEPT (ordinal) FROM input AS a JOIN input AS b USING (ordinal)",
            expected_sql: &["SELECT \"b\".\"x1\" AS \"x1\", \"b\".\"s\" AS \"s\" FROM"],
            expected_types: &[DatabricksType::Int, DatabricksType::String],
        },
        ConvertTestCase {
            description: "a table alias's column list renames the relation's columns in order",
            query: "SELECT q.b AS r, a FROM input AS q (o, a, b)",
            expected_sql: &["FROM \"input\" AS \"q\"(\"o\", \"a\", \"b\")"],
            expected_types: &[DatabricksType::String, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "LIMIT ALL keeps every row, a raw string keeps its backslashes, and adjacent strings join, a doubled quote too",
            query: "SELECT r'a\\nb' AS r, 'x' r'\\t' \"y\" AS j, 'it''s' AS q FROM input LIMIT ALL",
            expected_sql: &[
                "SELECT 'a\\nb' AS \"r\", 'x\\ty' AS \"j\", 'its' AS \"q\" FROM \"input\"",
            ],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::String,
                DatabricksType::String,
            ],
        },
        ConvertTestCase {
            description: "a LATERAL VIEW without a table alias is read by its columns alone",
            query: "SELECT ordinal, c1, c2 FROM input LATERAL VIEW posexplode(array('p', 'q')) AS c1, c2",
            expected_sql: &["AS \"__lateral_view_1\""],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::Int,
                DatabricksType::String,
            ],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<DatabricksType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

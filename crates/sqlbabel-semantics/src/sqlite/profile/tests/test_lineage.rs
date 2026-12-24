use sqlbabel_syntax::Dialect;

use crate::dialects::constants::SQLITE;
use crate::lineage::_helpers::findings::statement::statement_findings;
use crate::lineage::models::{LineageContext, Nullability};
use crate::lineage::tests::helpers::{found_findings, owned_findings};
use crate::lineage::tests::test_types::QueryFindingsTestCase;
use crate::sqlite::profile::tests::helpers::deep_sqlite_analysis;
use crate::sqlite::profile::tests::helpers::generic_calls;
use crate::sqlite::profile::tests::helpers::nested_derived_tables;
use crate::sqlite::profile::tests::helpers::sqlite_analysis_work;
use crate::sqlite::profile::tests::helpers::sqlite_outputs;
use crate::sqlite::profile::tests::helpers::sqlite_shop_schema;
use crate::sqlite::profile::tests::test_types::DeepSqliteTestCase;
use crate::sqlite::profile::tests::test_types::NestingWorkTestCase;
use crate::sqlite::profile::tests::test_types::SqliteOutputsTestCase;

#[test]
fn given_a_sqlite_query_sqlite_rejects_when_checking_then_the_broken_rule_is_found() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "a set operation's ORDER BY naming a branch column that is not an output",
            sql: "SELECT id FROM orders UNION ALL SELECT id FROM customers ORDER BY quantity",
            expected_findings: &[(
                "E201",
                "Set-operation ORDER BY references a non-output column",
                66,
            )],
        },
        QueryFindingsTestCase {
            description: "two CTEs under one name",
            sql: "WITH x AS (SELECT 1 AS a), x AS (SELECT 2 AS a) SELECT a FROM x",
            expected_findings: &[("E233", "Duplicate CTE name 'x'", 55)],
        },
        QueryFindingsTestCase {
            description: "fewer CTE column aliases than its outputs",
            sql: "WITH x(a) AS (SELECT 1, 2) SELECT a FROM x",
            expected_findings: &[(
                "E223",
                "CTE column alias count does not match its output column count",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "an inline window partitioned by another output's alias (3.40: no such column)",
            sql: "SELECT quantity AS q, sum(quantity) OVER (PARTITION BY q) AS x FROM orders",
            expected_findings: &[("E201", "Unknown column 'q' in table 'orders'", 55)],
        },
        QueryFindingsTestCase {
            description: "a named window ordered by another output's alias (3.40: no such column)",
            sql: "SELECT quantity AS q, sum(quantity) OVER w AS x FROM orders WINDOW w AS (ORDER BY q)",
            expected_findings: &[("E201", "Unknown column 'q' in table 'orders'", 82)],
        },
        QueryFindingsTestCase {
            description: "a projection reading an earlier output's alias (3.40: no such column)",
            sql: "SELECT quantity AS q, q + 1 AS r FROM orders",
            expected_findings: &[("E201", "Unknown column 'q' in table 'orders'", 22)],
        },
        QueryFindingsTestCase {
            description: "a projection reading a later output's alias (3.40: no such column)",
            sql: "SELECT q + 1 AS r, quantity AS q FROM orders",
            expected_findings: &[("E201", "Unknown column 'q' in table 'orders'", 7)],
        },
        QueryFindingsTestCase {
            description: "a subquery in the select list reading an output alias (3.40: no such column)",
            sql: "SELECT quantity AS q, (SELECT q) AS r FROM orders",
            expected_findings: &[(
                "E201",
                "Unknown column 'q' (not found in any referenced table)",
                30,
            )],
        },
        QueryFindingsTestCase {
            description: "a USING key read unqualified beside a comma item offering it (3.40: ambiguous)",
            sql: "SELECT id FROM orders a JOIN customers b USING (id), customers c",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'id' found in 3 referenced tables",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a USING key read unqualified beside a later ON join offering it (3.40: ambiguous)",
            sql: "SELECT id FROM orders a JOIN customers b USING (id) JOIN customers c ON c.id = a.id",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'id' found in 3 referenced tables",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a NATURAL key read unqualified beside a comma item offering it (3.40: ambiguous)",
            sql: "SELECT id FROM orders a NATURAL JOIN customers b, customers c",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'id' found in 3 referenced tables",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a USING key of a parenthesised join beside a later item offering it (3.40: ambiguous)",
            sql: "SELECT id FROM (orders a JOIN customers b USING (id)) JOIN customers c ON true",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'id' found in 3 referenced tables",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a ranking function without OVER",
            sql: "SELECT ROW_NUMBER() AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 0)],
        },
        QueryFindingsTestCase {
            description: "a column as the LIMIT",
            sql: "SELECT id FROM orders LIMIT quantity",
            expected_findings: &[(
                "E234",
                "LIMIT/OFFSET must be a non-negative constant numeric expression",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "UNION branches of different widths",
            sql: "SELECT id, status FROM orders UNION ALL SELECT id FROM orders",
            expected_findings: &[(
                "E216",
                "UNION operands return different column counts: left 2, right 1",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "an unknown column",
            sql: "SELECT nope FROM orders",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 7)],
        },
        QueryFindingsTestCase {
            description: "an unknown column with no FROM item, beside a double-quoted one SQLite reads as text (no such column)",
            sql: "SELECT \"nope\", nope",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                15,
            )],
        },
        QueryFindingsTestCase {
            description: "an unknown column in a CTE a compiled query reads (no such column)",
            sql: "WITH x AS (SELECT nope) SELECT * FROM x",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                18,
            )],
        },
        QueryFindingsTestCase {
            description: "0.0, a FLOAT, which SQLite does not fold beside AND (no such column)",
            sql: "SELECT 1 WHERE 0.0 AND nope",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                23,
            )],
        },
        QueryFindingsTestCase {
            description: "-0, which SQLite parses as a negation, not an integer (no such column)",
            sql: "SELECT 1 WHERE -0 AND nope",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                22,
            )],
        },
        QueryFindingsTestCase {
            description: "0e0, a FLOAT (no such column)",
            sql: "SELECT 1 WHERE 0e0 AND nope",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                23,
            )],
        },
        QueryFindingsTestCase {
            description: "'0', a string (no such column)",
            sql: "SELECT 1 WHERE '0' AND nope",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                23,
            )],
        },
        QueryFindingsTestCase {
            description: "NULL, which SQLite does not fold beside AND (no such column)",
            sql: "SELECT 1 WHERE NULL AND nope",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                24,
            )],
        },
        QueryFindingsTestCase {
            description: "0_0, a QNUMBER, which sqlite3GetInt32 does not read (no such column)",
            sql: "SELECT 1 WHERE 0_0 AND nope",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                23,
            )],
        },
        QueryFindingsTestCase {
            description: "NULL tested for NULL, which SQLite does not fold (no such column)",
            sql: "SELECT 1 WHERE NULL IS NULL AND nope",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                32,
            )],
        },
        QueryFindingsTestCase {
            description: "a literal tested IS NOT NULL, which folds to true (no such column)",
            sql: "SELECT 1 WHERE 1 IS NOT NULL AND nope",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                33,
            )],
        },
        QueryFindingsTestCase {
            description: "an empty IN whose operand calls a function, which SQLite keeps (no such column)",
            sql: "SELECT 1 WHERE abs(nope) IN ()",
            expected_findings: &[(
                "E201",
                "Unknown column 'nope' (not found in any referenced table)",
                19,
            )],
        },
    ];
    let schema = sqlite_shop_schema();
    for test_case in test_cases {
        assert_eq!(
            found_findings(test_case.sql, (Dialect::SQLite, &SQLITE, &schema)),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_sqlite_query_sqlite_accepts_when_checking_then_nothing_is_found() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "an unknown column in a CTE nothing reads, and beside AND 0, which SQLite never compiles (accepted)",
            sql: "WITH x AS (SELECT nope) SELECT 1 FROM orders WHERE 0 AND nope",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unknown column in a CTE a nested WITH's CTE of its name hides, so nothing compiled reads it (accepted)",
            sql: "WITH a AS (SELECT nope) SELECT 1 FROM (WITH a AS (SELECT 1) SELECT * FROM a)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a recursive CTE reading itself, not the outer CTE of its name (accepted)",
            sql: "WITH c AS (SELECT 1 a) SELECT * FROM (WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<3) SELECT * FROM c)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "00, which sqlite3GetInt32 reads as 0, beside AND (accepted)",
            sql: "SELECT 1 WHERE 00 AND nope",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "(0), parenthesized, beside AND (accepted)",
            sql: "SELECT 1 WHERE (0) AND nope",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "0x0 beside AND (accepted)",
            sql: "SELECT 1 WHERE 0x0 AND nope",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "0x00 after AND (accepted)",
            sql: "SELECT 1 WHERE nope AND 0x00",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "((00)) after AND (accepted)",
            sql: "SELECT 1 WHERE nope AND ((00))",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a literal tested IS NULL, which SQLite folds to 0, beside AND (accepted)",
            sql: "SELECT 1 WHERE (-'a') IS NULL AND nope",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a literal IS (NULL), read as a NULL test (accepted)",
            sql: "SELECT 1 WHERE 5 IS (NULL) AND nope",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an empty IN, which drops its operand (accepted)",
            sql: "SELECT nope NOT IN ()",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an empty IN beside AND (accepted)",
            sql: "SELECT 1 WHERE nope IN () AND nope",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a nested select list's named window reading the enclosing query's alias (3.40: accepted)",
            sql: "SELECT quantity AS q FROM orders WHERE EXISTS (SELECT sum(1) OVER w FROM customers WINDOW w AS (ORDER BY q))",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a later comma group's item (3.40: accepted)",
            sql: "SELECT 1 FROM orders a JOIN customers c ON b.id = c.id, customers b",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a later item of its own join chain (3.40: accepted)",
            sql: "SELECT 1 FROM orders a JOIN customers b ON c.id = a.id JOIN customers c ON true",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a USING key a later USING join merges again (3.40: accepted)",
            sql: "SELECT id FROM orders a JOIN customers b USING (id) JOIN customers c USING (id)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a USING key outer joins merge again (3.40: accepted)",
            sql: "SELECT id FROM orders a LEFT JOIN customers b USING (id) RIGHT JOIN customers c USING (id)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an output alias read in WHERE, GROUP BY and HAVING (3.40: accepted)",
            sql: "SELECT quantity AS q, count(*) AS n FROM orders WHERE q > 0 GROUP BY q HAVING q > 0",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a subquery in WHERE reading an output alias (3.40: accepted)",
            sql: "SELECT quantity AS q FROM orders WHERE (SELECT q) > 0",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a subquery's select list reading the enclosing query's alias (3.40: accepted)",
            sql: "SELECT quantity AS q FROM orders WHERE EXISTS (SELECT q)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a window in ORDER BY reading an output alias (3.40: accepted)",
            sql: "SELECT quantity AS q FROM orders ORDER BY sum(quantity) OVER (ORDER BY q)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a named window only ORDER BY reads, ordered by an output alias (3.40: accepted)",
            sql: "SELECT quantity AS q FROM orders WINDOW w AS (ORDER BY q) ORDER BY sum(quantity) OVER w",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a set operation's ORDER BY naming an output in upper case",
            sql: "SELECT id FROM orders UNION ALL SELECT id FROM customers ORDER BY ID",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a set operation's ORDER BY naming an upper-case output in lower case",
            sql: "SELECT ID FROM orders UNION ALL SELECT ID FROM customers ORDER BY id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a bare column in an aggregate query, read from any row of its group",
            sql: "SELECT id, status, SUM(price) AS total FROM orders GROUP BY id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "HAVING reads a column neither grouped nor aggregated",
            sql: "SELECT status FROM orders GROUP BY id HAVING price > 1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "two FROM items under one alias, no column read through it",
            sql: "SELECT 1 AS one FROM orders AS a, customers AS a",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a negative LIMIT, which SQLite reads as no limit",
            sql: "SELECT id FROM orders LIMIT -1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a text column as a predicate and text plus a number",
            sql: "SELECT status + 1 AS bumped FROM orders WHERE status",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a quoted name in another case, which SQLite matches",
            sql: "SELECT \"STATUS\", COUNT(*) AS n FROM orders GROUP BY status",
            expected_findings: &[],
        },
    ];
    let schema = sqlite_shop_schema();
    for test_case in test_cases {
        assert_eq!(
            found_findings(test_case.sql, (Dialect::SQLite, &SQLITE, &schema)),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_sqlite_outputs_when_typing_then_only_one_storage_class_values_are_typed() {
    let test_cases = [
        SqliteOutputsTestCase {
            description: "literals have the storage class typeof() reports",
            sql: "SELECT 1 AS i, 1.5 AS r, 1e3 AS e, 'a' AS t, NULL AS n",
            expected_outputs: &[
                ("i", Some("INTEGER"), Nullability::NonNull),
                ("r", Some("REAL"), Nullability::NonNull),
                ("e", Some("REAL"), Nullability::NonNull),
                ("t", Some("TEXT"), Nullability::NonNull),
                ("n", None, Nullability::Nullable),
            ],
        },
        SqliteOutputsTestCase {
            description: "casts type by affinity; NUMERIC affinity is INTEGER or REAL by value",
            sql: "SELECT CAST(price AS VARCHAR(10)) AS t, CAST(status AS BIGINT) AS i, \
                  CAST(id AS DOUBLE) AS r, CAST(price AS DECIMAL(10,2)) AS d, \
                  CAST(status AS DATE) AS dt FROM orders",
            expected_outputs: &[
                ("t", Some("TEXT"), Nullability::Unknown),
                ("i", Some("INTEGER"), Nullability::Unknown),
                ("r", Some("REAL"), Nullability::Unknown),
                ("d", None, Nullability::Unknown),
                ("dt", None, Nullability::Unknown),
            ],
        },
        SqliteOutputsTestCase {
            description: "BINARY and VARBINARY have numeric affinity, unlike BLOB, SMALLINT and CHAR",
            sql: "SELECT CAST(status AS BINARY) AS b, CAST(status AS VARBINARY(10)) AS v, \
                  CAST(status AS BLOB) AS bl, CAST(status AS SMALLINT) AS s, \
                  CAST(status AS CHAR(3)) AS c FROM orders",
            expected_outputs: &[
                ("b", None, Nullability::Unknown),
                ("v", None, Nullability::Unknown),
                ("bl", Some("BLOB"), Nullability::Unknown),
                ("s", Some("INTEGER"), Nullability::Unknown),
                ("c", Some("TEXT"), Nullability::Unknown),
            ],
        },
        SqliteOutputsTestCase {
            description: "computed values have no one type, and a division can be NULL",
            sql: "SELECT SUM(quantity) AS s, quantity / 0 AS q, UPPER(status) AS u FROM orders",
            expected_outputs: &[
                ("s", None, Nullability::Unknown),
                ("q", None, Nullability::Unknown),
                ("u", None, Nullability::Unknown),
            ],
        },
        SqliteOutputsTestCase {
            description: "a column keeps its declared type; an unaliased expression is unnamed",
            sql: "SELECT price, quantity * 2 FROM orders",
            expected_outputs: &[
                ("price", Some("REAL"), Nullability::Unknown),
                ("", None, Nullability::Unknown),
            ],
        },
        SqliteOutputsTestCase {
            description: "VALUES columns are named column1, column2",
            sql: "SELECT * FROM (VALUES (1, 'a'))",
            expected_outputs: &[
                ("column1", Some("INTEGER"), Nullability::NonNull),
                ("column2", Some("TEXT"), Nullability::NonNull),
            ],
        },
    ];
    let schema = sqlite_shop_schema();
    for test_case in test_cases {
        assert_eq!(
            sqlite_outputs(&schema, test_case.sql),
            test_case
                .expected_outputs
                .iter()
                .map(|(name, data_type, nullability)| {
                    (
                        (*name).to_owned(),
                        data_type.map(str::to_owned),
                        *nullability,
                    )
                })
                .collect::<Vec<(String, Option<String>, Nullability)>>(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_sqlite_window_only_calls_by_name_when_checking_then_each_without_over_is_found() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "row_number without OVER, as sqlite3 refuses it",
            sql: "SELECT row_number() AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "rank without OVER, as sqlite3 refuses it",
            sql: "SELECT rank() AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "dense_rank without OVER, as sqlite3 refuses it",
            sql: "SELECT dense_rank() AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "percent_rank without OVER, as sqlite3 refuses it",
            sql: "SELECT percent_rank() AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "cume_dist without OVER, as sqlite3 refuses it",
            sql: "SELECT cume_dist() AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "ntile without OVER, as sqlite3 refuses it",
            sql: "SELECT ntile(2) AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "lag without OVER, as sqlite3 refuses it",
            sql: "SELECT lag(id) AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "lead without OVER, as sqlite3 refuses it",
            sql: "SELECT lead(id) AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "first_value without OVER, as sqlite3 refuses it",
            sql: "SELECT first_value(id) AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "last_value without OVER, as sqlite3 refuses it",
            sql: "SELECT last_value(id) AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "nth_value without OVER, as sqlite3 refuses it",
            sql: "SELECT nth_value(id, 1) AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "an ordinary call by name",
            sql: "SELECT upper(status) AS r FROM orders",
            expected_findings: &[],
        },
    ];
    let schema = sqlite_shop_schema();
    for test_case in test_cases {
        let context = LineageContext {
            profile: &SQLITE,
            schema: &schema,
            sql: Some(test_case.sql),
        };
        let statement = generic_calls(test_case.sql);
        assert_eq!(
            statement_findings(&statement, context)
                .into_iter()
                .map(|finding| (
                    finding.code,
                    finding.message,
                    finding.span.map_or(0, |span| span.start)
                ))
                .collect::<Vec<_>>(),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_sqlite_tree_nested_to_the_parser_limit_when_analysed_on_a_small_stack_then_it_completes()
{
    let test_cases = [
        DeepSqliteTestCase {
            description: "998 nested derived tables, a tree about 2,000 levels deep",
            sql: nested_derived_tables(998),
            expected_result: Ok((1998, 1, 0)),
        },
        DeepSqliteTestCase {
            description: "990 chained additions in one output",
            sql: format!("SELECT 1{} AS a FROM orders", " + 1".repeat(990)),
            expected_result: Ok((993, 1, 0)),
        },
        DeepSqliteTestCase {
            description: "derived tables nested past the parser limit are refused",
            sql: nested_derived_tables(1100),
            expected_result: Err("the statement nests too deeply"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            deep_sqlite_analysis(test_case.sql),
            test_case.expected_result.map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_sqlite_nesting_when_analysed_twice_as_deep_then_the_work_at_most_doubles() {
    let test_cases = [
        NestingWorkTestCase {
            description: "derived tables, each filtered on the one inside",
            shape: |depth| {
                (0..depth).fold("SELECT id FROM orders".to_owned(), |query, _| {
                    format!("SELECT * FROM ({query}) AS t WHERE t.id > 0")
                })
            },
            expected_growth_at_most: 2,
        },
        NestingWorkTestCase {
            description: "a UNION ALL chain, each branch reading the chain inside",
            shape: |depth| {
                (0..depth).fold("SELECT id FROM orders".to_owned(), |query, _| {
                    format!("SELECT id FROM orders UNION ALL SELECT * FROM ({query}) AS t")
                })
            },
            expected_growth_at_most: 2,
        },
        NestingWorkTestCase {
            description: "joins, each on the one before",
            shape: |depth| {
                let joined: String = (1..=depth)
                    .map(|index| {
                        format!(
                            " JOIN orders AS o{index} ON o{index}.id = o{}.id",
                            index - 1
                        )
                    })
                    .collect();
                format!("SELECT o0.id FROM orders AS o0{joined}")
            },
            expected_growth_at_most: 2,
        },
        NestingWorkTestCase {
            description: "CASE nested in its THEN",
            shape: |depth| {
                let value: String = (0..depth).fold("id".to_owned(), |value, _| {
                    format!("CASE WHEN quantity > 0 THEN {value} ELSE 0 END")
                });
                format!("SELECT {value} AS x FROM orders")
            },
            expected_growth_at_most: 2,
        },
        NestingWorkTestCase {
            description: "scalar subqueries, each projecting the one inside",
            shape: |depth| {
                let value: String = (0..depth).fold("id".to_owned(), |value, _| {
                    format!("(SELECT {value} FROM orders AS o LIMIT 1)")
                });
                format!("SELECT {value} AS x FROM orders")
            },
            expected_growth_at_most: 2,
        },
    ];
    for test_case in test_cases {
        let shallow: usize = sqlite_analysis_work((test_case.shape)(200));
        let deep: usize = sqlite_analysis_work((test_case.shape)(400));
        assert!(
            deep <= shallow * test_case.expected_growth_at_most,
            "{}: {shallow} resolutions and traces at 200 levels, {deep} at 400",
            test_case.description
        );
    }
}

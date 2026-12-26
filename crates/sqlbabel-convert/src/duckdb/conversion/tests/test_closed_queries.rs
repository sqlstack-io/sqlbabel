//! A temporary table of constant rows is read as the first common table expression of its query.

use crate::duckdb::analysis::main::closed_query::inlined_query;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_a_temporary_table_when_inlining_then_only_closed_rows_become_a_common_table_expression() {
    let table = r#"CREATE TEMPORARY TABLE "SAMPLE_1" AS SELECT * FROM (SELECT 1 AS "X" UNION ALL SELECT 2)"#;
    let rows = r#""SAMPLE_1" AS (SELECT * FROM (SELECT 1 AS "X" UNION ALL SELECT 2))"#;
    let test_cases = [
        MetricTestCase {
            description: "a query with its own common table expressions reads the table first",
            setup: Some(table.to_owned()),
            query: r#"WITH "INPUT" AS (SELECT 3 AS "Y") SELECT sum("X") FROM "SAMPLE_1""#
                .to_owned(),
            expected_sql: Some(
                r#"WITH "SAMPLE_1" AS (SELECT * FROM (SELECT 1 AS "X" UNION ALL SELECT 2)), "INPUT" AS (SELECT 3 AS "Y") SELECT sum("X") FROM "SAMPLE_1""#,
            ),
        },
        MetricTestCase {
            description: "a plain query gains one common table expression",
            setup: Some(table.to_owned()),
            query: r#"SELECT sum("X") FROM "SAMPLE_1""#.to_owned(),
            expected_sql: Some(
                r#"WITH "SAMPLE_1" AS (SELECT * FROM (SELECT 1 AS "X" UNION ALL SELECT 2)) SELECT sum("X") FROM "SAMPLE_1""#,
            ),
        },
        MetricTestCase {
            description: "a table built from another table is not closed",
            setup: Some(r#"CREATE TEMPORARY TABLE "SAMPLE_1" AS SELECT * FROM items"#.to_owned()),
            query: r#"SELECT sum("X") FROM "SAMPLE_1""#.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a recursive query cannot take a leading common table expression",
            setup: Some(table.to_owned()),
            query: r#"WITH RECURSIVE "R" AS (SELECT 1) SELECT sum("X") FROM "SAMPLE_1""#.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a query defining the same name would shadow the table",
            setup: Some(table.to_owned()),
            query: format!(r#"WITH {rows} SELECT sum("X") FROM "SAMPLE_1""#),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a persistent table may be read by later statements",
            setup: Some(r#"CREATE TABLE "SAMPLE_1" AS SELECT 1 AS "X""#.to_owned()),
            query: r#"SELECT sum("X") FROM "SAMPLE_1""#.to_owned(),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let actual = inlined_query(
            test_case.setup.as_deref().expect("temporary table"),
            &test_case.query,
        );
        assert_eq!(
            actual.as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

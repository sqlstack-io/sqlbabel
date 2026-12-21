//! The setup writer can read only snapshots whose complete history is known.

use crate::duckdb::analysis::main::analyze_databricks_setup::analyze_databricks_setup;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_a_database_copy_when_inserting_then_read_the_original_snapshot() {
    let setup = r#"ATTACH ':memory:' AS "A"; CREATE SCHEMA "A"."STORE";
        CREATE TABLE "A"."STORE"."ITEMS" ("SKU" DECIMAL(38,0));
        INSERT INTO "A"."STORE"."ITEMS" VALUES (8);
        ATTACH ':memory:' AS "B"; COPY FROM DATABASE "A" TO "B";
        INSERT INTO "A"."STORE"."ITEMS" VALUES (3)"#;
    let query = r#"SELECT "SKU" FROM "B"."STORE"."ITEMS" ORDER BY "SKU""#;
    let test_cases = [
        MetricTestCase {
            description: "later insert does not reach the copy",
            setup: Some(setup.to_owned()),
            query: query.to_owned(),
            expected_sql: Some(
                "WITH `snapshot_rows` AS (SELECT CAST(CAST('8' AS INT) AS DECIMAL(38,0)) AS `SKU`) SELECT `SKU` AS `SKU` FROM `snapshot_rows` ORDER BY `SKU` ASC NULLS LAST",
            ),
        },
        MetricTestCase {
            description: "reserved database name invalidates the source of the copy",
            setup: Some(setup.replace("\"A\"", "\"MAIN\"")),
            query: query.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "external catalogue",
            setup: Some(setup.replace(":memory:", "inventory.db")),
            query: query.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "missing schema after drop",
            setup: Some(format!(r#"{setup}; DROP SCHEMA "B"."STORE" CASCADE"#)),
            query: query.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "write to an unknown table",
            setup: Some(setup.replace(r#""ITEMS" VALUES (3)"#, r#""OTHER" VALUES (3)"#)),
            query: query.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "extra consumer statement",
            setup: Some(setup.to_owned()),
            query: format!("{query}; SELECT 42"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let actual = analyze_databricks_setup(
            test_case.setup.as_deref().expect("snapshot setup"),
            &test_case.query,
        );
        assert_eq!(
            actual.ok().map(|result| result.sql).as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

//! The setup writer can read only snapshots whose complete history is known.

use crate::duckdb::analysis::main::analyze_databricks_setup::analyze_databricks_setup;
use crate::duckdb::conversion::main::open_input::open_input;
use crate::duckdb::conversion::tests::test_types::MetricTestCase;

#[test]
fn given_invalid_catalogue_setup_when_reading_metadata_then_refuse() {
    let local = "database_name = current_database() AND schema_name = current_schema()";
    let test_cases = [
        MetricTestCase {
            description: "a later valid schema cannot mask an unknown earlier selection",
            setup: Some(r#"ATTACH ':memory:' AS "A"; CREATE SCHEMA "A"."STORE"; USE "A"."MISSING"; USE "A"."STORE""#.to_owned()),
            query: r#"SELECT CURRENT_SCHEMA() AS "CURRENT_SCHEMA()""#.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "an overflowing assignment cannot be discarded before a constant read",
            setup: Some(r#"SET VARIABLE "QTY" = CAST(-100 AS DECIMAL(2,0))"#.to_owned()),
            query: r#"SELECT CAST(1 AS DECIMAL(1,0)) AS "N""#.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "macro shadows a zero-argument catalogue lookup",
            setup: Some(r#"CREATE MACRO "CURRENT_DATABASE"(x DOUBLE) AS x * 2"#.to_owned()),
            query: format!(r#"SELECT function_name AS "name", coalesce(comment, 'user-defined function') AS "description", 'SQL' AS "language" FROM duckdb_functions() WHERE {local} AND function_type = 'macro' AND function_name = 'CURRENT_DATABASE'"#),
            expected_sql: None,
        },
        MetricTestCase {
            description: "type name is already registered",
            setup: Some(r#"CREATE TYPE "INTEGER" AS DECIMAL(10,0)"#.to_owned()),
            query: format!("SELECT count(*)::DECIMAL(18,0) AS N, max(comment) AS NOTE FROM duckdb_types() WHERE {local} AND NOT internal AND type_name = 'INTEGER'"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "insert must target the qualified table",
            setup: Some("SELECT error('Stage scripts require a fresh database') WHERE EXISTS (SELECT 1 FROM duckdb_databases() WHERE lower(database_name) = '_sqlbabel'); CREATE SCHEMA _sqlbabel; CREATE TABLE _sqlbabel.file_formats (file_format_name VARCHAR PRIMARY KEY, file_format_type VARCHAR, field_delimiter VARCHAR, skip_header DECIMAL(38,0), comment VARCHAR); BEGIN TRANSACTION; INSERT INTO _sqlbabelXfile_formats VALUES ('FILES', 'CSV', ',', 0, NULL); COMMIT".to_owned()),
            query: r#"SELECT file_format_name AS "name", file_format_type AS "type" FROM _sqlbabel.file_formats WHERE file_format_name = 'FILES'"#.to_owned(),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let actual = analyze_databricks_setup(
            test_case.setup.as_deref().expect("catalogue setup"),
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

#[test]
fn given_a_refresh_when_reading_a_clone_then_keep_the_rows_at_copy_time() {
    let setup = r#"CREATE TABLE "BASE" ("K" DECIMAL(38,0), "V" DECIMAL(38,0));
        INSERT INTO "BASE" VALUES (7, 9);
        CREATE TABLE "CURRENT_ROWS" AS SELECT "K", "V" + 4 AS "V" FROM "BASE";
        CREATE TABLE "SAVED" AS SELECT * FROM "CURRENT_ROWS";
        INSERT INTO "BASE" VALUES (1, 6);
        BEGIN TRANSACTION; DELETE FROM "CURRENT_ROWS";
        INSERT INTO "CURRENT_ROWS" SELECT "K", "V" + 4 AS "V" FROM "BASE"; COMMIT"#;
    let query = r#"SELECT "K", "V" FROM "SAVED" ORDER BY "K""#;
    assert!(open_input(|| analyze_databricks_setup(setup, query)).is_err());
    let tag = r#"CREATE MACRO "ADJUST"(x DECIMAL(38,0)) AS (x + 5)::DECIMAL(38,0);
        CREATE TEMP TABLE "tag_TITLE" (tag_value VARCHAR);
        INSERT INTO "tag_TITLE" VALUES ('New')"#;
    let read = r#"SELECT (SELECT tag_value FROM "tag_TITLE") AS "TAG_VALUE""#;
    let test_cases = [
        MetricTestCase {
            description: "the clone excludes the later insert",
            setup: Some(setup.to_owned()),
            query: query.to_owned(),
            expected_sql: Some(
                "WITH `snapshot_rows` AS (SELECT CAST(CAST('7' AS INT) AS DECIMAL(38,0)) AS `K`, CAST(CAST('13' AS INT) AS DECIMAL(38,0)) AS `V`) SELECT `K` AS `K`, `V` AS `V` FROM `snapshot_rows` ORDER BY `K` ASC NULLS LAST",
            ),
        },
        MetricTestCase {
            description: "refresh projection differs from definition",
            setup: Some(setup.replacen("+ 4", "+ 1", 1)),
            query: query.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "unfinished refresh",
            setup: Some(setup.replace("; COMMIT", "")),
            query: query.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "tag is present",
            setup: Some(tag.to_owned()),
            query: read.to_owned(),
            expected_sql: Some("SELECT 'New' AS `TAG_VALUE`"),
        },
        MetricTestCase {
            description: "empty scalar lookup returns typed null",
            setup: Some(format!(r#"{tag}; DELETE FROM "tag_TITLE""#)),
            query: read.to_owned(),
            expected_sql: Some("SELECT CAST(NULL AS STRING) AS `TAG_VALUE`"),
        },
        MetricTestCase {
            description: "a different tag table has unknown contents",
            setup: Some(tag.to_owned()),
            query: read.replace("tag_TITLE", "tag_OTHER"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let actual = analyze_databricks_setup(
            test_case.setup.as_deref().expect("catalogue setup"),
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

#[test]
fn given_a_database_copy_when_inserting_then_read_the_original_snapshot() {
    let setup = r#"ATTACH ':memory:' AS "A"; CREATE SCHEMA "A"."STORE";
        CREATE TABLE "A"."STORE"."ITEMS" ("SKU" DECIMAL(38,0));
        INSERT INTO "A"."STORE"."ITEMS" VALUES (8);
        ATTACH ':memory:' AS "B"; COPY FROM DATABASE "A" TO "B";
        INSERT INTO "A"."STORE"."ITEMS" VALUES (3)"#;
    let query = r#"SELECT "SKU" FROM "B"."STORE"."ITEMS" ORDER BY "SKU""#;
    assert!(open_input(|| analyze_databricks_setup(setup, query)).is_err());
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

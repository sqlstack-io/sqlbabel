//! DuckDB effect cases stay local except for a single verified, isolated CSV input.

use crate::cases::tests::helpers::{load_in_dialect, observed_problem_in};
use crate::cases::tests::test_types::{DialectLoadTestCase, UtilityQueryTestCase};

#[test]
fn given_duckdb_metadata_reads_when_loading_then_only_local_commands_run_without_an_input_cte() {
    let test_cases = [
        UtilityQueryTestCase {
            description: "list local tables",
            query: "PRAGMA show_tables",
            expected_sql: Some("PRAGMA show_tables"),
        },
        UtilityQueryTestCase {
            description: "read columns",
            query: "PRAGMA table_info('items')",
            expected_sql: Some("PRAGMA table_info('items')"),
        },
        UtilityQueryTestCase {
            description: "call the metadata function",
            query: "CALL pragma_table_info('items')",
            expected_sql: Some("CALL pragma_table_info('items')"),
        },
        UtilityQueryTestCase {
            description: "explain a query",
            query: "EXPLAIN ANALYZE SELECT 1",
            expected_sql: Some("EXPLAIN ANALYZE SELECT 1"),
        },
        UtilityQueryTestCase {
            description: "no settings",
            query: "PRAGMA threads=2",
            expected_sql: None,
        },
        UtilityQueryTestCase {
            description: "no arbitrary calls",
            query: "CALL arbitrary_function()",
            expected_sql: None,
        },
        UtilityQueryTestCase {
            description: "one statement",
            query: "PRAGMA show_tables; SELECT 1",
            expected_sql: None,
        },
        UtilityQueryTestCase {
            description: "no writes",
            query: "EXPLAIN ANALYZE DELETE FROM items",
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("temporary directory");
        let result = load_in_dialect(
            directory.path(),
            ("SELECT a FROM input ORDER BY a", test_case.query),
            "duckdb",
        );
        let sql = result
            .as_ref()
            .map(|cases| cases[1].source_sql.as_str())
            .map_err(|message| message.rsplit(": ").next().unwrap_or(message));
        assert_eq!(
            sql,
            test_case
                .expected_sql
                .ok_or("a query must start with SELECT or WITH"),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_duckdb_effect_case_when_loading_then_its_scope_is_checked_with_the_duckdb_scanner() {
    let test_cases = [
        DialectLoadTestCase {
            description: "use a schema in the in-memory database",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"USE memory.archive\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "use cannot name a different database",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"USE external_db.archive\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a USE statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "attach a new in-memory catalog",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ATTACH ':memory:' AS inventory (READ_WRITE)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "detach the catalog attached by setup",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"ATTACH ':memory:' AS inventory\"]\n\n[case.effect]\nstatements = [\"DETACH Inventory\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "copy the local schema to a fresh catalog",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"ATTACH ':memory:' AS inventory\"]\n\n[case.effect]\nstatements = [\"COPY FROM DATABASE memory TO inventory (SCHEMA)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "a different destination is not the attached catalog",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"ATTACH ':memory:' AS inventory\"]\n\n[case.effect]\nstatements = [\"COPY FROM DATABASE memory TO archive (SCHEMA)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a COPY statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "a storage extension is not an in-memory database",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ATTACH ':memory:' AS inventory (TYPE sqlite)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a ATTACH statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "a modifying CTE feeds a local insert",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"WITH moved AS (DELETE FROM t RETURNING a) INSERT INTO u SELECT a FROM moved\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "a modifying CTE projects its own inserted rows",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nreturning = true\nstatements = [\"WITH added AS (INSERT INTO t VALUES (7) RETURNING *) SELECT a + 2 FROM added\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "a modifying CTE cannot introduce a file source",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nreturning = true\nstatements = [\"WITH added AS (INSERT INTO t VALUES (7) RETURNING *) SELECT a FROM 'items.csv'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a WITH statement"),
        },
        DialectLoadTestCase {
            description: "extension maintenance is not a table update",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"UPDATE EXTENSIONS\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("updates extensions outside the case"),
        },
        DialectLoadTestCase {
            description: "an insert loads",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "CREATE OR REPLACE TEMP TABLE ... AS loads",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE OR REPLACE TEMP TABLE t2 AS SELECT a FROM t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "a secure view loads",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE SECURE VIEW v AS SELECT a FROM t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "an UPDATE's SET is no setting",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"UPDATE t SET a = 2 WHERE a = 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "ALTER, MERGE, TRUNCATE and DROP load",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t RENAME TO t2\", \"MERGE INTO t2 USING t3 ON t2.a = t3.a WHEN MATCHED THEN DELETE\", \"TRUNCATE t2\", \"DROP TABLE IF EXISTS t2\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "attaching a database is outside the case",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ATTACH 'x.db' AS x\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a ATTACH statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "one staged CSV has an exact input identity",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"COPY t FROM '/Volumes/data/docs/files/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef.csv' (FORMAT CSV, HEADER TRUE)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "a CSV path without the digest is not a staged fixture",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"COPY t FROM '/Volumes/data/docs/files/items.csv' (FORMAT CSV, HEADER TRUE)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a COPY statement"),
        },
        DialectLoadTestCase {
            description: "COPY writes a file",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"COPY t TO 'x.csv'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a COPY statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "installing an extension is outside the case",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSTALL httpfs\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a INSTALL statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "loading an extension is outside the case",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"LOAD httpfs\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a LOAD statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "exporting a database writes files",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"EXPORT DATABASE 'd'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a EXPORT statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "importing a database reads files",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"IMPORT DATABASE 'd'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a IMPORT statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "a pragma is outside the case",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"PRAGMA enable_progress_bar\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a PRAGMA statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "a setting is outside the case",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET threads = 4\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a SET statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "a transaction and its end load",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN TRANSACTION\", \"INSERT INTO t VALUES (1)\", \"COMMIT\", \"START TRANSACTION\", \"ROLLBACK\", \"BEGIN\", \"ABORT\", \"BEGIN\", \"END\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "a variable set and reset loads",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET VARIABLE v = 4\", \"INSERT INTO t VALUES (getvariable('v'))\", \"RESET VARIABLE v\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "a prepared statement, its execution and its release load",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"PREPARE p AS INSERT INTO t VALUES ($1)\", \"EXECUTE p(4)\", \"DEALLOCATE p\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "a reset setting is outside the case",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"RESET threads\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a RESET statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "a setting written as a variable's value still reads outside the case",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET VARIABLE v = getenv('HOME')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names `getenv`, which reaches outside the case"),
        },
        DialectLoadTestCase {
            description: "a prepared COPY still writes a file",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"PREPARE p AS COPY t TO 'x.csv'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names `COPY`, which reaches outside the case"),
        },
        DialectLoadTestCase {
            description: "a statement the list does not name is refused",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CALL dbgen(sf = 0.01)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a CALL statement, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "a secret is an object an effect case may not create",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE SECRET s (TYPE s3)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("acts on a SECRET object, which an effect case may not create"),
        },
        DialectLoadTestCase {
            description: "a file reader reaches outside the case",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT * FROM read_csv('x.csv')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names `read_csv`, which reaches outside the case"),
        },
        DialectLoadTestCase {
            description: "a file scan reaches outside the case",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT * FROM parquet_scan('x.parquet')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names `parquet_scan`, which reaches outside the case"),
        },
        DialectLoadTestCase {
            description: "a string read as a table is a file",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE t2 AS SELECT * FROM 'x.parquet'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("reads `x.parquet` as a table, which DuckDB reads from a file"),
        },
        DialectLoadTestCase {
            description: "a quoted name holding a path is a file",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT * FROM \\\"x.csv\\\"\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names `x.csv`, which reaches outside the case"),
        },
        DialectLoadTestCase {
            description: "the environment is outside the case",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (getenv('HOME'))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names `getenv`, which reaches outside the case"),
        },
        DialectLoadTestCase {
            description: "the setup is checked too",
            dialect: "duckdb",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"ATTACH ':memory:' AS x\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a ATTACH statement, which an effect case may not run"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            observed_problem_in(
                test_case.dialect,
                (test_case.replace, test_case.with),
                test_case.expected_problem
            )
            .as_deref(),
            test_case.expected_problem,
            "{}",
            test_case.description
        );
    }
}

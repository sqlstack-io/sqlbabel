//! DuckDB effect cases loaded with their scope checked by the DuckDB scanner: only tables the case makes, nothing that reaches a file or another database.

use crate::cases::tests::helpers::observed_problem_in;
use crate::cases::tests::test_types::DialectLoadTestCase;

#[test]
fn given_a_duckdb_effect_case_when_loading_then_its_scope_is_checked_with_the_duckdb_scanner() {
    let test_cases = [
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

//! Effect cases loaded with their scope checked by each warehouse's parser.

use crate::cases::tests::helpers::observed_problem_in;
use crate::cases::tests::test_types::DialectLoadTestCase;

#[test]
fn given_an_effect_case_when_loading_then_the_warehouse_checks_its_scope() {
    let test_cases = [
        DialectLoadTestCase {
            description: "a staged query must read the exact file created in setup",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: r#"setup = ["CREATE STAGE inbox", "COPY INTO @inbox/units.sql FROM (SELECT 'SELECT 4 AS N') FILE_FORMAT = (TYPE = CSV COMPRESSION = NONE) SINGLE = TRUE"]
query = "EXECUTE IMMEDIATE FROM @inbox/other.sql""#,
            expected_problem: Some("create the inspected object in setup"),
        },
        DialectLoadTestCase {
            description: "a type probe cannot drop an unrelated type",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: r#"setup = ['CREATE TYPE UNITS_TYPE AS NUMBER(10,0)', 'DROP TYPE OTHER_TYPE']
query = """SHOW TYPES IN SCHEMA ->> SELECT COUNT(*) AS N, MAX("comment") AS NOTE FROM $1 WHERE "name" = 'UNITS_TYPE'""""#,
            expected_problem: Some("create the inspected object in setup"),
        },
        DialectLoadTestCase {
            description: "a metadata-only stage cannot enable directory listing",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: r#"setup = ["CREATE STAGE ARCHIVE URL = 's3://example-bucket/orders/' DIRECTORY = (ENABLE = TRUE) COMMENT = 'Daily files'"]
query = """SHOW STAGES IN SCHEMA ->> SELECT "name", "type", "comment" FROM $1 WHERE "name" = 'ARCHIVE'""""#,
            expected_problem: Some("create the inspected object in setup"),
        },
        DialectLoadTestCase {
            description: "a direct tag lookup must use the stage created in the case",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "setup = [\"CREATE STAGE INBOX\", \"CREATE TAG LABEL\", \"ALTER STAGE INBOX SET TAG LABEL = 'daily'\"]\nquery = \"SELECT SYSTEM$GET_TAG('LABEL', 'OTHER', 'STAGE') AS TAG_VALUE\"",
            expected_problem: Some("is not CREATE TABLE"),
        },
        DialectLoadTestCase {
            description: "a typed snapshot cannot set a tag on another table",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: r#"setup = ['CREATE TRANSIENT TABLE ITEMS (ID INT, UNITS INT)', 'INSERT INTO ITEMS VALUES (1, 2)', 'SET LOCAL_WH = CURRENT_WAREHOUSE()', 'CREATE OR ALTER TRANSIENT DYNAMIC TABLE TOTALS (ID INT, UNITS INT) TARGET_LAG = DOWNSTREAM WAREHOUSE = $LOCAL_WH REFRESH_MODE = FULL INITIALIZE = ON_CREATE AS SELECT ID, UNITS + 1 AS UNITS FROM ITEMS', 'CREATE TAG LABEL', "ALTER DYNAMIC TABLE OTHER SET TAG LABEL = 'daily'"]
query = "SELECT SYSTEM$GET_TAG('LABEL', 'TOTALS', 'TABLE') AS TAG_VALUE""#,
            expected_problem: Some("is not CREATE TABLE"),
        },
        DialectLoadTestCase {
            description: "a downstream snapshot cannot select from an unrelated base",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "setup = ['CREATE TRANSIENT TABLE ITEMS (ID INT, UNITS INT)', 'INSERT INTO ITEMS VALUES (1, 2)', 'SET LOCAL_WH = CURRENT_WAREHOUSE()', 'CREATE TRANSIENT DYNAMIC TABLE TOTALS TARGET_LAG = DOWNSTREAM WAREHOUSE = $LOCAL_WH REFRESH_MODE = FULL INITIALIZE = ON_CREATE AS SELECT ID, UNITS + 1 AS UNITS FROM OTHER']\nquery = 'DESC DYNAMIC TABLE TOTALS ->> SELECT \"name\", \"type\", \"comment\" FROM $1 ORDER BY \"name\"'",
            expected_problem: Some("create the inspected object in setup"),
        },
        DialectLoadTestCase {
            description: "a sequence metadata pipe cannot inspect a different sequence",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "setup = [\"CREATE SEQUENCE IDS START = 7 INCREMENT = 2 ORDER\"]\nquery = 'DESC SEQUENCE OTHER ->> SELECT \"name\", \"next_value\", \"interval\", \"ordered\" FROM $1'",
            expected_problem: Some("create the inspected object in setup"),
        },
        DialectLoadTestCase {
            description: "a function metadata setup may change only its own comment",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "setup = [\"CREATE FUNCTION CALC_ADD(N NUMBER) RETURNS NUMBER LANGUAGE SQL AS 'N + 2'\", \"ALTER FUNCTION CALC_OTHER(NUMBER) UNSET COMMENT\"]\nquery = 'DESC FUNCTION CALC_ADD(NUMBER) ->> SELECT \"property\", \"value\" FROM $1 ORDER BY \"property\"'",
            expected_problem: Some("create the inspected function in setup"),
        },
        DialectLoadTestCase {
            description: "a metadata read needs the local function definition",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "setup = [\"CREATE FUNCTION CALC_ADD(N NUMBER) RETURNS NUMBER LANGUAGE SQL AS 'N + 2'\"]\nquery = 'DESC FUNCTION CALC_ADD(NUMBER) ->> SELECT \"property\", \"value\" FROM $1 ORDER BY \"property\"'",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "a metadata pipe cannot read another table",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "setup = [\"CREATE TABLE items (id INT)\"]\nquery = 'SHOW PRIMARY KEYS IN TABLE other ->> SELECT \"table_name\", \"column_name\" FROM $1'",
            expected_problem: Some("create each metadata target in setup"),
        },
        DialectLoadTestCase {
            description: "a metadata pipe reads the created table",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "setup = [\"CREATE TABLE items (id INT)\"]\nquery = 'SHOW PRIMARY KEYS IN TABLE items ->> SELECT \"table_name\", \"column_name\" FROM $1'",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "an immediate read cannot execute a preexisting variable",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "query = \"EXECUTE IMMEDIATE $local_query\"",
            expected_problem: Some("assign the query variable once in setup"),
        },
        DialectLoadTestCase {
            description: "an immediate read cannot execute a variable containing DDL",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "setup = [\"SET local_query = 'DROP TABLE t'\"]\nquery = \"EXECUTE IMMEDIATE $local_query\"",
            expected_problem: Some("the assigned query must select a literal integer"),
        },
        DialectLoadTestCase {
            description: "Snowflake requires isolated setup",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("Snowflake effects require setup"),
        },
        DialectLoadTestCase {
            description: "Snowflake reads local rows and tables around an insert",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }, { catalogue = \"tables\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "a semicolon inside the inline handler is not a statement separator",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION calc_rows(N DOUBLE) RETURNS TABLE (UNITS DOUBLE) LANGUAGE JAVASCRIPT AS '({processRow: function(row, writer, context) {writer.writeRow({UNITS: row.N + 3});}})'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "a second statement after a valid handler is rejected",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION calc_rows(N DOUBLE) RETURNS TABLE (UNITS DOUBLE) LANGUAGE JAVASCRIPT AS '({processRow: function(row, writer, context) {writer.writeRow({UNITS: row.N + 3});}})'; DROP TABLE t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("must be one statement, without `;`"),
        },
        DialectLoadTestCase {
            description: "Snowflake needs probe values",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\nvalues = false\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("Snowflake effects require successful row probes"),
        },
        DialectLoadTestCase {
            description: "Snowflake rejects a write in another schema",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"DELETE FROM other.t WHERE i = 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("outside the local table and view grammar"),
        },
        DialectLoadTestCase {
            description: "Snowflake rejects an out-of-schema probe",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "setup = [\"CREATE TABLE t (i INT)\"]\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"TRUNCATE TABLE t\"]\nstate = [{ table = \"other.t\" }]",
            expected_problem: Some("Snowflake reads only local table rows"),
        },
        DialectLoadTestCase {
            description: "Databricks checks the scope and loads it",
            dialect: "databricks",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "SQLite checks the scope and loads an insert",
            dialect: "sqlite",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "SQLite reads or sets foreign-key enforcement",
            dialect: "sqlite",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"PRAGMA foreign_keys = ON\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "on SQLite, attaching a database file is outside the case",
            dialect: "sqlite",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ATTACH 'x.db' AS x\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "on SQLite, VACUUM INTO writes a file",
            dialect: "sqlite",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"VACUUM INTO 'x.db'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "on SQLite, a pragma other than foreign_keys is outside the case",
            dialect: "sqlite",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"PRAGMA journal_mode = OFF\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a pragma other than foreign_keys"),
        },
        DialectLoadTestCase {
            description: "on SQLite, SQLite's own tables are outside the case",
            dialect: "sqlite",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"DELETE FROM sqlite_sequence\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names `sqlite_sequence`, which reaches outside the case"),
        },
        DialectLoadTestCase {
            description: "on SQLite, a call loading an extension is outside the case",
            dialect: "sqlite",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT load_extension('x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names `load_extension`, which reaches outside the case"),
        },
        DialectLoadTestCase {
            description: "on SQLite, a virtual table is outside the case",
            dialect: "sqlite",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE VIRTUAL TABLE v USING fts5 (a)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates a virtual table, which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "on SQLite, a VIRTUAL generated column is no virtual table",
            dialect: "sqlite",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE t (a INTEGER, b INTEGER AS (a * 2) VIRTUAL)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "on SQLite, the setup is checked too",
            dialect: "sqlite",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"ATTACH ':memory:' AS x\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("which an effect case may not run"),
        },
        DialectLoadTestCase {
            description: "PostgreSQL checks the scope and loads it",
            dialect: "postgres",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        DialectLoadTestCase {
            description: "on Databricks, a BEGIN ATOMIC function still may not hold `;`",
            dialect: "databricks",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a INT) RETURNS INT BEGIN ATOMIC SELECT a + 1; END\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("must be one statement, without `;`"),
        },
        DialectLoadTestCase {
            description: "on SQLite, a BEGIN ATOMIC function still may not hold `;`",
            dialect: "sqlite",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a INT) RETURNS INT BEGIN ATOMIC SELECT a + 1; END\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("must be one statement, without `;`"),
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

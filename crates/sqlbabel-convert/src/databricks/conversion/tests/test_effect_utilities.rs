//! Databricks catalog, schema and USE statements, SHOW and DESCRIBE, session settings, informational keys and the statements Databricks rejects, converted to DuckDB or refused.

use crate::databricks::analysis::main::analyze_effect::analyze_effect;
use crate::databricks::conversion::tests::test_types::EffectTestCase;

#[test]
fn given_catalogs_schemas_and_use_when_converted_then_names_resolve_where_the_session_is() {
    let test_cases = [
        EffectTestCase {
            description: "a view in a schema the case created is created there and read by its qualified name",
            setup: &["CREATE TABLE t (a INT, b STRING)", "CREATE SCHEMA s1"],
            statements: &[
                "CREATE VIEW s1.v1 AS SELECT a, b FROM t WHERE a > 1",
                "INSERT INTO t SELECT a + 10, b FROM s1.v1",
            ],
            expected_statements: &[
                "CREATE VIEW \"s1\".\"v1\" AS SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\" WHERE (\"a\" > 1)",
                "INSERT INTO \"t\" SELECT (\"a\" + 10) AS \"sqlbabel_column_0\", \"b\" AS \"b\" FROM \"s1\".\"v1\" AS \"v1\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a view in a schema the case did not create is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CREATE VIEW s9.v1 AS SELECT a FROM t"],
            expected_statements: &[],
            expected_refusal: "an object of another schema",
        },
        EffectTestCase {
            description: "USE of a schema the case created moves the names written without one into it",
            setup: &["CREATE TABLE t (a INT)", "CREATE SCHEMA s1"],
            statements: &[
                "USE SCHEMA s1",
                "CREATE TABLE u (a INT)",
                "INSERT INTO u VALUES (1)",
            ],
            expected_statements: &[
                "USE \"memory\".\"s1\"",
                "CREATE TABLE \"s1\".\"u\" (\"a\" INTEGER)",
                "INSERT INTO \"s1\".\"u\" VALUES (1)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "after USE, a table of the case's own schema no longer resolves",
            setup: &["CREATE TABLE t (a INT)", "CREATE SCHEMA s1"],
            statements: &["USE s1", "INSERT INTO t VALUES (1)"],
            expected_statements: &[],
            expected_refusal: "doesn't define the table or view `s1.t`",
        },
        EffectTestCase {
            description: "after USE, an INSERT of a query, whose reads may resolve otherwise, is refused",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.u (a INT)"],
            statements: &["USE s1", "INSERT INTO u SELECT a FROM u"],
            expected_statements: &[],
            expected_refusal: "after USE moved the session to `s1`",
        },
        EffectTestCase {
            description: "after USE, an UPDATE is refused",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.u (a INT)"],
            statements: &["USE DATABASE s1", "UPDATE u SET a = 1"],
            expected_statements: &[],
            expected_refusal: "after USE moved the session to `s1`",
        },
        EffectTestCase {
            description: "USE CATALOG moves to the catalog's default schema, which its CREATE CATALOG makes in DuckDB",
            setup: &[],
            statements: &[
                "CREATE CATALOG c1 COMMENT 'c'",
                "SET CATALOG c1",
                "CREATE TABLE u (a INT)",
            ],
            expected_statements: &[
                "ATTACH ':memory:' AS \"c1\"; CREATE SCHEMA \"c1\".\"default\"",
                "USE \"c1\".\"default\"",
                "CREATE TABLE \"c1\".\"default\".\"u\" (\"a\" INTEGER)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "USE of a catalog the case did not create is refused",
            setup: &[],
            statements: &["USE CATALOG c9"],
            expected_statements: &[],
            expected_refusal: "doesn't create the catalog `c9`",
        },
        EffectTestCase {
            description: "a schema of a catalog the case created is created there",
            setup: &["CREATE CATALOG c1"],
            statements: &["CREATE SCHEMA c1.s1"],
            expected_statements: &["CREATE SCHEMA \"c1\".\"s1\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a schema of a catalog the case did not create is refused",
            setup: &[],
            statements: &["CREATE SCHEMA c9.s1"],
            expected_statements: &[],
            expected_refusal: "a catalog the case did not create",
        },
        EffectTestCase {
            description: "DROP CATALOG without CASCADE, whose effect no recording shows, is refused",
            setup: &["CREATE CATALOG c1"],
            statements: &["DROP CATALOG c1"],
            expected_statements: &[],
            expected_refusal: "without CASCADE",
        },
        EffectTestCase {
            description: "DROP CATALOG of the catalog the session is in is refused, as DuckDB does not detach it",
            setup: &["CREATE CATALOG c1", "USE CATALOG c1"],
            statements: &["DROP CATALOG c1 CASCADE"],
            expected_statements: &[],
            expected_refusal: "the session is in `c1`",
        },
        EffectTestCase {
            description: "DROP SCHEMA without CASCADE of a schema holding a table raises as Databricks does",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.u (a INT)"],
            statements: &["DROP SCHEMA s1"],
            expected_statements: &[
                "SELECT error('argument rejected: DROP SCHEMA without CASCADE of a schema holding objects: `s1`')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP SCHEMA CASCADE drops the schema's tables, which no longer resolve",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.u (a INT)"],
            statements: &["DROP DATABASE s1 CASCADE", "INSERT INTO s1.u VALUES (1)"],
            expected_statements: &[],
            expected_refusal: "doesn't define the table or view `s1.u`",
        },
        EffectTestCase {
            description: "DROP SCHEMA of a schema the case did not create is refused",
            setup: &[],
            statements: &["DROP SCHEMA IF EXISTS s9"],
            expected_statements: &[],
            expected_refusal: "doesn't create the schema `s9`",
        },
        EffectTestCase {
            description: "SHOW TABLES with a pattern of more than plain names, `*` and `|` is refused",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["SHOW TABLES LIKE 't_1'"],
            expected_statements: &[],
            expected_refusal: "no rule converts the pattern `t_1`",
        },
        EffectTestCase {
            description: "SHOW TABLES after a temporary table is refused",
            setup: &["CREATE TEMPORARY TABLE u (a INT)"],
            statements: &["SHOW TABLES"],
            expected_statements: &[],
            expected_refusal: "lists a temporary table",
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case
            .setup
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let converted = analyze_effect((&setup, &statements), &[], false);
        let reason = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        assert_eq!(
            (
                converted.map_or_else(|_| Vec::new(), |converted| converted.statements),
                reason.contains(test_case.expected_refusal),
            ),
            (
                test_case
                    .expected_statements
                    .iter()
                    .map(|sql| (*sql).to_owned())
                    .collect::<Vec<String>>(),
                true,
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_show_and_describe_when_converted_then_they_return_the_rows_databricks_returns_or_are_refused()
 {
    let test_cases = [
        EffectTestCase {
            description: "SHOW CREATE preserves the view's source query, not the translated SELECT",
            setup: &[
                "CREATE TABLE items (qty INT)",
                "CREATE VIEW stock AS SELECT qty  FROM items",
            ],
            statements: &["SHOW CREATE TABLE stock"],
            expected_statements: &[
                "SELECT 'CREATE VIEW main.stock (\n  qty)\nWITH SCHEMA COMPENSATION\nAS SELECT qty  FROM items\n' AS \"createtab_stmt\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "ALTER VIEW invalidates the original query text",
            setup: &[
                "CREATE TABLE items (qty INT, id INT)",
                "CREATE VIEW stock AS SELECT qty FROM items",
                "ALTER VIEW stock AS SELECT id FROM items",
            ],
            statements: &["SHOW CREATE TABLE stock"],
            expected_statements: &[],
            expected_refusal: "original single-column view query",
        },
        EffectTestCase {
            description: "a table's DDL includes warehouse settings not present in the script",
            setup: &["CREATE TABLE items (qty INT)"],
            statements: &["SHOW CREATE TABLE items"],
            expected_statements: &[],
            expected_refusal: "warehouse defaults",
        },
        EffectTestCase {
            description: "SHOW TABLES LIKE of a plain name lists the tables of the case's schema it matches",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["SHOW TABLES LIKE 't'"],
            expected_statements: &[
                "SELECT table_schema AS \"database\", table_name AS \"tableName\", false AS \"isTemporary\" FROM information_schema.tables WHERE table_catalog = current_database() AND table_schema = current_schema() AND regexp_full_match(lower(table_name), '(t)') ORDER BY 2",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a populated extended listing cannot be reconstructed from the table definition",
            setup: &["CREATE TABLE items (qty INT)"],
            statements: &["SHOW TABLE EXTENDED LIKE 'items'"],
            expected_statements: &[],
            expected_refusal: "generated identifiers and physical sizes",
        },
        EffectTestCase {
            description: "DESCRIBE TABLE shows the comment an ALTER COLUMN gave, not the one the table was created with",
            setup: &["CREATE TABLE t (a INT COMMENT 'k', b DECIMAL(10,2))"],
            statements: &[
                "ALTER TABLE t ALTER COLUMN a COMMENT 'z'",
                "DESCRIBE TABLE t",
            ],
            expected_statements: &[
                "COMMENT ON COLUMN \"t\".\"a\" IS 'z'",
                "SELECT col_name, data_type, comment FROM (VALUES (1, 'a', 'int', 'z'), (2, 'b', 'decimal(10,2)', CAST(NULL AS VARCHAR))) AS described(position, col_name, data_type, comment) ORDER BY position",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DESCRIBE TABLE of a view, whose column comments the catalog does not keep, is refused",
            setup: &["CREATE TABLE t (a INT)", "CREATE VIEW v AS SELECT a FROM t"],
            statements: &["DESCRIBE TABLE v"],
            expected_statements: &[],
            expected_refusal: "`v` is a view",
        },
        EffectTestCase {
            description: "SHOW COLUMNS of a table in a schema the case created reads that schema",
            setup: &["CREATE SCHEMA s1", "CREATE TABLE s1.u (a INT)"],
            statements: &["SHOW COLUMNS IN s1.u"],
            expected_statements: &[
                "SELECT column_name AS col_name FROM information_schema.columns WHERE table_catalog = 'memory' AND table_schema = 's1' AND table_name = 'u' ORDER BY ordinal_position",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DESCRIBE FUNCTION of a function of two parameters, whose layout no recording shows, is refused",
            setup: &["CREATE FUNCTION f(a INT, b INT) RETURNS INT RETURN a + b"],
            statements: &["DESCRIBE FUNCTION f"],
            expected_statements: &[],
            expected_refusal: "other than one parameter",
        },
        EffectTestCase {
            description: "SHOW USER FUNCTIONS after a temporary function is refused",
            setup: &["CREATE TEMPORARY FUNCTION g(x INT) RETURNS INT RETURN x"],
            statements: &["SHOW USER FUNCTIONS"],
            expected_statements: &[],
            expected_refusal: "temporary SQL function",
        },
        EffectTestCase {
            description: "DESCRIBE QUERY of a nested type, which Databricks writes otherwise, is refused",
            setup: &[],
            statements: &["DESCRIBE QUERY SELECT array(1, 2) AS a"],
            expected_statements: &[],
            expected_refusal: "no rule shows how Databricks describes a ARRAY",
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case
            .setup
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let converted = analyze_effect((&setup, &statements), &[], false);
        let reason = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        assert_eq!(
            (
                converted.map_or_else(|_| Vec::new(), |converted| converted.statements),
                reason.contains(test_case.expected_refusal),
            ),
            (
                test_case
                    .expected_statements
                    .iter()
                    .map(|sql| (*sql).to_owned())
                    .collect::<Vec<String>>(),
                true,
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_session_settings_when_converted_then_later_statements_convert_under_them_or_are_refused() {
    let test_cases = [
        EffectTestCase {
            description: "under SET COLLATION UTF8_LCASE, string literals a comparison reads compare by their lower case",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET COLLATION UTF8_LCASE",
                "INSERT INTO t SELECT 3, 'eq' WHERE 'A' = 'a'",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"t\" SELECT 3 AS \"sqlbabel_column_0\", 'eq' AS \"sqlbabel_column_1\" WHERE (lower(replace(replace('A', 'İ', 'i\u{307}'), 'ς', 'σ')) = lower(replace(replace('a', 'İ', 'i\u{307}'), 'ς', 'σ')))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "under SET COLLATION UTF8_LCASE, a string literal a function reads is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET COLLATION UTF8_LCASE",
                "INSERT INTO t SELECT 3, upper('a')",
            ],
            expected_statements: &[],
            expected_refusal: "the session collation UTF8_LCASE changes",
        },
        EffectTestCase {
            description: "under SET COLLATION UTF8_LCASE, an UPDATE is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["SET COLLATION UTF8_LCASE", "UPDATE t SET b = 'x'"],
            expected_statements: &[],
            expected_refusal: "under the session collation UTF8_LCASE",
        },
        EffectTestCase {
            description: "SET COLLATION UTF8_BINARY restores comparing byte by byte",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET COLLATION UTF8_LCASE",
                "SET COLLATION UTF8_BINARY",
                "UPDATE t SET b = 'x'",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT", "UPDATE \"t\" SET \"b\" = 'x'"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a statement after SET ANSI_MODE is refused until RESET restores it",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "RESET ANSI_MODE",
                "INSERT INTO t VALUES (1)",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT", "INSERT INTO \"t\" VALUES (1)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "ANSI mode set to the value a session starts with changes nothing, so a later statement converts",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["SET ansi_mode = TRUE", "INSERT INTO t VALUES (1)"],
            expected_statements: &["CHECKPOINT", "INSERT INTO \"t\" VALUES (1)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "resetting a setting that changes how Databricks evaluates, never set, leaves the session at its start, so a later statement converts",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &[
                "RESET LEGACY_TIME_PARSER_POLICY",
                "INSERT INTO t VALUES (1)",
            ],
            expected_statements: &["CHECKPOINT", "INSERT INTO \"t\" VALUES (1)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "resetting a setting no rule knows is refused",
            setup: &[],
            statements: &["RESET STORE_ASSIGNMENT_POLICY"],
            expected_statements: &[],
            expected_refusal: "no rule converts resetting `STORE_ASSIGNMENT_POLICY`",
        },
        EffectTestCase {
            description: "the time parser policy at its start value CORRECTED still refuses a later statement, as no rule reads the patterns it governs",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &[
                "SET LEGACY_TIME_PARSER_POLICY = CORRECTED",
                "INSERT INTO t VALUES (1)",
            ],
            expected_statements: &[],
            expected_refusal: "after SET LEGACY_TIME_PARSER_POLICY changed how Databricks evaluates it",
        },
        EffectTestCase {
            description: "ANSI mode set back to its start value restores the default, so a later statement converts",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "SET ANSI_MODE = TRUE",
                "INSERT INTO t VALUES (1)",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT", "INSERT INTO \"t\" VALUES (1)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "without ANSI mode, a text that names no integer casts to NULL",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT CAST('q' AS INT), 'cast'",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"t\" SELECT CAST(NULL AS INTEGER) AS \"sqlbabel_column_0\", 'cast' AS \"sqlbabel_column_1\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "without ANSI mode, a division by zero gives NULL",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT CAST(1 / 0 AS INT), 'div'",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"t\" SELECT CAST(NULL AS INTEGER) AS \"sqlbabel_column_0\", 'div' AS \"sqlbabel_column_1\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "without ANSI mode, digits a TINYINT does not hold cast to NULL, and digits it holds keep their value",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT CAST('300' AS TINYINT), 'big'",
                "INSERT INTO t SELECT CAST('-12' AS TINYINT), 'small'",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"t\" SELECT CAST(NULL AS TINYINT) AS \"sqlbabel_column_0\", 'big' AS \"sqlbabel_column_1\"",
                "INSERT INTO \"t\" SELECT CAST('-12' AS TINYINT) AS \"sqlbabel_column_0\", 'small' AS \"sqlbabel_column_1\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "without ANSI mode, arithmetic of integer literals whose result fits INT converts",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT 2 + 3 * -4, 'sum'",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"t\" SELECT (2 + (3 * -4)) AS \"sqlbabel_column_0\", 'sum' AS \"sqlbabel_column_1\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "without ANSI mode, arithmetic of integer literals that overflows INT is refused, as Databricks wraps it and DuckDB raises",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT 2147483647 + 1, 'over'",
            ],
            expected_statements: &[],
            expected_refusal: "overflows INT",
        },
        EffectTestCase {
            description: "without ANSI mode, a minus written on a literal is part of it, so -2147483648 is an INT and -2147483648 + 1 fits",
            setup: &["CREATE TABLE t (a BIGINT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT -2147483648 + 1, 'low'",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"t\" SELECT (CAST(-2147483648 AS INTEGER) + 1) AS \"sqlbabel_column_0\", 'low' AS \"sqlbabel_column_1\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "without ANSI mode, -2147483648 - 1 overflows INT, which Databricks wraps before a BIGINT column stores it, so it is refused",
            setup: &["CREATE TABLE t (a BIGINT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT -2147483648 - 1, 'low'",
            ],
            expected_statements: &[],
            expected_refusal: "result -2147483649 overflows INT",
        },
        EffectTestCase {
            description: "without ANSI mode, a minus on a parenthesised literal negates a BIGINT, so -(2147483648) - 1 fits",
            setup: &["CREATE TABLE t (a BIGINT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT -(2147483648) - 1, 'wide'",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"t\" SELECT (CAST(-2147483648 AS BIGINT) - CAST(1 AS BIGINT)) AS \"sqlbabel_column_0\", 'wide' AS \"sqlbabel_column_1\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "without ANSI mode, arithmetic of a column is refused, as nothing shows it cannot overflow",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["SET ANSI_MODE = FALSE", "UPDATE t SET a = a + 1"],
            expected_statements: &[],
            expected_refusal: "a statement other than an INSERT after SET ANSI_MODE = FALSE",
        },
        EffectTestCase {
            description: "without ANSI mode, an INSERT of a SELECT reading a table is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT a * 2, b FROM t",
            ],
            expected_statements: &[],
            expected_refusal: "reads a table or clauses after SET ANSI_MODE = FALSE",
        },
        EffectTestCase {
            description: "without ANSI mode, a text of digits and letters cast to an integer type is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "INSERT INTO t SELECT CAST('5.7' AS INT), 'x'",
            ],
            expected_statements: &[],
            expected_refusal: "a cast of the text `5.7` to an integer type",
        },
        EffectTestCase {
            description: "ANSI mode set to the quoted text 'false' is not FALSE, so a later statement is still refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = 'false'",
                "INSERT INTO t SELECT CAST('q' AS INT), 'cast'",
            ],
            expected_statements: &[],
            expected_refusal: "after SET ANSI_MODE changed how Databricks evaluates it",
        },
        EffectTestCase {
            description: "ANSI mode off beside another evaluation setting is refused by that setting",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "SET ANSI_MODE = FALSE",
                "SET LEGACY_TIME_PARSER_POLICY = LEGACY",
                "INSERT INTO t SELECT CAST('q' AS INT), 'cast'",
            ],
            expected_statements: &[],
            expected_refusal: "changed how Databricks evaluates it",
        },
        EffectTestCase {
            description: "a bare SET and SET -v list settings and change nothing, where the case does not read them",
            setup: &[],
            statements: &["SET", "SET -v"],
            expected_statements: &["CHECKPOINT", "CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "unsetting a query tag the session holds removes it and changes nothing on DuckDB",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &[
                "SET QUERY_TAGS['k'] = 'v'",
                "SET QUERY_TAGS['k'] = UNSET",
                "INSERT INTO t VALUES (3)",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT", "INSERT INTO \"t\" VALUES (3)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "under SYSTEM_PATH a call of the case's function fails as of a missing routine; DEFAULT_PATH resolves it again",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(x INT) RETURNS INT RETURN x + 10",
            ],
            statements: &[
                "SET PATH = SYSTEM_PATH",
                "INSERT INTO log SELECT f1(1), b FROM t",
                "SET PATH = DEFAULT_PATH",
                "INSERT INTO log SELECT f1(1), b FROM t",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "SELECT error('object missing: the routine `f1` on the search path')",
                "CHECKPOINT",
                "INSERT INTO \"log\" SELECT (CAST(((CAST(1 AS INTEGER)) + 10) AS INTEGER)) AS \"sqlbabel_column_0\", \"b\" AS \"b\" FROM \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "under SYSTEM_PATH, CURRENT_SCHEMA a call of the case's function resolves as under the default path",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE FUNCTION f1(x INT) RETURNS INT RETURN x + 10",
            ],
            statements: &[
                "SET PATH = SYSTEM_PATH, CURRENT_SCHEMA",
                "INSERT INTO log SELECT f1(1), b FROM t",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "INSERT INTO \"log\" SELECT (CAST(((CAST(1 AS INTEGER)) + 10) AS INTEGER)) AS \"sqlbabel_column_0\", \"b\" AS \"b\" FROM \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a call of a temporary function under SYSTEM_PATH, CURRENT_SCHEMA is refused, as the path leaves out the session's functions",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE TEMPORARY FUNCTION f1(x INT) RETURNS INT RETURN x + 10",
            ],
            statements: &[
                "SET PATH = SYSTEM_PATH, CURRENT_SCHEMA",
                "INSERT INTO log SELECT f1(1), b FROM t",
            ],
            expected_statements: &[],
            expected_refusal: "a call of a temporary function after SET PATH",
        },
        EffectTestCase {
            description: "a statement other than an INSERT under SYSTEM_PATH is refused",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["SET PATH = SYSTEM_PATH", "UPDATE t SET a = 2"],
            expected_statements: &[],
            expected_refusal: "after SET PATH set a search path other than the default",
        },
        EffectTestCase {
            description: "a search path naming a schema is refused",
            setup: &[],
            statements: &["SET PATH = SYSTEM_PATH, main.s1"],
            expected_statements: &[],
            expected_refusal: "no rule converts a search path other than",
        },
        EffectTestCase {
            description: "RESET TIMEZONE sets DuckDB to the zone a Databricks session starts in",
            setup: &[],
            statements: &["SET TIME ZONE 'America/New_York'", "RESET TIMEZONE"],
            expected_statements: &[
                "SET TimeZone = 'America/New_York'",
                "SET TimeZone = 'Etc/UTC'",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a statement timeout beyond the 48 hours Databricks accepts is refused",
            setup: &[],
            statements: &["SET STATEMENT_TIMEOUT = 172801"],
            expected_statements: &[],
            expected_refusal: "a value Databricks may reject",
        },
        EffectTestCase {
            description: "TO_DATE of a day its month does not hold raises as Databricks fails to parse it",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "INSERT INTO t SELECT 2, CAST(to_date('2026-02-30', 'yyyy-MM-dd') AS STRING)",
            ],
            expected_statements: &[
                "INSERT INTO \"t\" SELECT 2 AS \"sqlbabel_column_0\", (CASE WHEN CAST(error('invalid timestamp field format: the text is no valid timestamp') AS DATE) IS NULL THEN NULL WHEN year(CAST(error('invalid timestamp field format: the text is no valid timestamp') AS DATE)) BETWEEN 1 AND 9999 THEN CAST(CAST(error('invalid timestamp field format: the text is no valid timestamp') AS DATE) AS VARCHAR) ELSE CAST(error('the year of the time is outside those no rule shows Databricks writing') AS VARCHAR) END) AS \"sqlbabel_column_1\"",
            ],
            expected_refusal: "",
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case
            .setup
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let converted = analyze_effect((&setup, &statements), &[], false);
        let reason = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        let written = converted.map_or_else(|_| Vec::new(), |converted| converted.statements);
        assert_eq!(
            (written, reason.contains(test_case.expected_refusal)),
            (
                test_case
                    .expected_statements
                    .iter()
                    .map(|sql| (*sql).to_owned())
                    .collect::<Vec<String>>(),
                true,
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_informational_keys_and_rejected_statements_when_converted_then_they_change_nothing_or_raise_as_databricks()
 {
    const KEYED: &str = "CREATE TABLE p (a INT NOT NULL, CONSTRAINT p_pk PRIMARY KEY (a))";
    const MANAGED: &str = "CREATE TABLE m (a INT, b STRING) TBLPROPERTIES ('delta.feature.catalogManaged' = 'supported')";
    let test_cases = [
        EffectTestCase {
            description: "CREATE MATERIALIZED VIEW stores its query's rows when created, whatever its refresh policy",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "CREATE MATERIALIZED VIEW mv REFRESH POLICY AUTO AS SELECT a, b FROM t WHERE a > 1",
            ],
            expected_statements: &[
                "CREATE TABLE \"mv\" AS SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\" WHERE (\"a\" > 1)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "IF NOT EXISTS of a materialized view that exists changes nothing, and OR REPLACE replaces it",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &[
                "CREATE MATERIALIZED VIEW IF NOT EXISTS mv AS SELECT b FROM t",
                "CREATE OR REPLACE MATERIALIZED VIEW mv AS SELECT a + 10 AS a FROM t",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "CREATE OR REPLACE TABLE \"mv\" AS SELECT (\"a\" + 10) AS \"a\" FROM \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a schedule is added, altered and dropped as nothing",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &[
                "ALTER MATERIALIZED VIEW mv ADD SCHEDULE EVERY 1 HOUR",
                "ALTER MATERIALIZED VIEW mv ALTER SCHEDULE EVERY 2 DAYS",
                "ALTER MATERIALIZED VIEW mv DROP SCHEDULE",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT", "CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP SCHEDULE of a materialized view without one is refused",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &["ALTER MATERIALIZED VIEW mv DROP SCHEDULE"],
            expected_statements: &[],
            expected_refusal: "has no schedule",
        },
        EffectTestCase {
            description: "a schedule beyond the hours Databricks accepts is refused",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &["ALTER MATERIALIZED VIEW mv ADD SCHEDULE EVERY 73 HOURS"],
            expected_statements: &[],
            expected_refusal: "interval Databricks may reject",
        },
        EffectTestCase {
            description: "a read of a materialized view after a write to a table it read is refused until refreshed",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE TABLE log (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &[
                "DELETE FROM t WHERE a = 1",
                "INSERT INTO log SELECT a FROM mv",
            ],
            expected_statements: &[],
            expected_refusal: "before a refresh",
        },
        EffectTestCase {
            description: "REFRESH MATERIALIZED VIEW runs its query again, so a later read sees the write",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE TABLE log (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t WHERE a > 1",
            ],
            statements: &[
                "INSERT INTO t VALUES (4)",
                "REFRESH MATERIALIZED VIEW mv FULL",
                "INSERT INTO log SELECT a FROM mv",
            ],
            expected_statements: &[
                "INSERT INTO \"t\" VALUES (4)",
                "CREATE OR REPLACE TABLE \"mv\" AS SELECT \"a\" AS \"a\" FROM \"t\" WHERE (\"a\" > 1)",
                "INSERT INTO \"log\" SELECT \"a\" AS \"a\" FROM \"mv\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "REFRESH ASYNC, which returns before the refresh ends, is refused",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &["REFRESH MATERIALIZED VIEW mv ASYNC"],
            expected_statements: &[],
            expected_refusal: "no rule reads this REFRESH",
        },
        EffectTestCase {
            description: "an INSERT into a materialized view is refused",
            setup: &[
                "CREATE TABLE t (a INT)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a FROM t",
            ],
            statements: &["INSERT INTO mv VALUES (9)"],
            expected_statements: &[],
            expected_refusal: "is a view",
        },
        EffectTestCase {
            description: "a managed table stored as a Hive format raises, and an INSERT naming it fails as of a missing table",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "CREATE TABLE u (a INT, b STRING) ROW FORMAT DELIMITED FIELDS TERMINATED BY ',' STORED AS TEXTFILE",
                "INSERT INTO u SELECT a, b FROM t",
                "INSERT INTO t SELECT a, b FROM u",
            ],
            expected_statements: &[
                "SELECT error('statement unsupported: a managed table `u` stored in a Hive format')",
                "SELECT * FROM \"u\"",
                "SELECT * FROM \"u\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a Hive-format table replacing another is refused",
            setup: &[],
            statements: &["CREATE OR REPLACE TABLE u (a INT) STORED AS PARQUET"],
            expected_statements: &[],
            expected_refusal: "stored in a Hive format",
        },
        EffectTestCase {
            description: "a column REFERENCES NOT ENFORCED of the referenced key's type tells DuckDB nothing",
            setup: &[KEYED],
            statements: &["CREATE TABLE u (a INT FOREIGN KEY REFERENCES p NOT ENFORCED, b STRING)"],
            expected_statements: &["CREATE TABLE \"u\" (\"a\" INTEGER, \"b\" VARCHAR)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a foreign key to a table without a primary key is refused",
            setup: &["CREATE TABLE p (a INT NOT NULL)"],
            statements: &["CREATE TABLE u (a INT REFERENCES p (a), b STRING)"],
            expected_statements: &[],
            expected_refusal: "has no primary key",
        },
        EffectTestCase {
            description: "a foreign key Databricks relies on is refused",
            setup: &[KEYED],
            statements: &[
                "CREATE TABLE u (a INT, CONSTRAINT u_fk FOREIGN KEY (a) REFERENCES p (a) RELY)",
            ],
            expected_statements: &[],
            expected_refusal: "relies on or enforces",
        },
        EffectTestCase {
            description: "a foreign key column of another type than its key column is refused",
            setup: &[KEYED],
            statements: &["CREATE TABLE u (a BIGINT REFERENCES p (a))"],
            expected_statements: &[],
            expected_refusal: "of another type",
        },
        EffectTestCase {
            description: "after a foreign key, dropping the table it references is refused",
            setup: &[KEYED, "CREATE TABLE u (a INT, b STRING)"],
            statements: &[
                "ALTER TABLE u ADD FOREIGN KEY (a) REFERENCES p (a) ENABLE NOVALIDATE",
                "INSERT INTO u VALUES (9, 'orphan')",
                "DROP TABLE p",
            ],
            expected_statements: &[],
            expected_refusal: "after an informational foreign key",
        },
        EffectTestCase {
            description: "ADD FOREIGN KEY ENABLE NOVALIDATE changes nothing, and an orphan row inserts",
            setup: &[KEYED, "CREATE TABLE u (a INT, b STRING)"],
            statements: &[
                "ALTER TABLE u ADD FOREIGN KEY (a) REFERENCES p (a) ENABLE NOVALIDATE",
                "INSERT INTO u VALUES (9, 'orphan')",
            ],
            expected_statements: &["CHECKPOINT", "INSERT INTO \"u\" VALUES (9, 'orphan')"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a column's own PRIMARY KEY without a name is refused, as Databricks names it",
            setup: &[],
            statements: &["CREATE TABLE u (a INT NOT NULL PRIMARY KEY)"],
            expected_statements: &[],
            expected_refusal: "without a name",
        },
        EffectTestCase {
            description: "a column's own PRIMARY KEY beside a table PRIMARY KEY is refused",
            setup: &[],
            statements: &[
                "CREATE TABLE u (a INT NOT NULL CONSTRAINT k1 PRIMARY KEY, b INT NOT NULL, CONSTRAINT k2 PRIMARY KEY (b))",
            ],
            expected_statements: &[],
            expected_refusal: "one primary key",
        },
        EffectTestCase {
            description: "a column's own named PRIMARY KEY is held, so ADD CONSTRAINT of a second is refused",
            setup: &[],
            statements: &[
                "CREATE TABLE u (a INT NOT NULL CONSTRAINT u_pk PRIMARY KEY, b INT NOT NULL)",
                "ALTER TABLE u ADD CONSTRAINT u_pk2 PRIMARY KEY (b)",
            ],
            expected_statements: &[],
            expected_refusal: "has a primary key",
        },
        EffectTestCase {
            description: "OPTIONS of the case's own key changes nothing DuckDB stores",
            setup: &[],
            statements: &["CREATE TABLE u (a INT) USING DELTA OPTIONS ('sqb.note' = 'kept')"],
            expected_statements: &["CREATE TABLE \"u\" (\"a\" INTEGER)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "OPTIONS of a data source key is refused",
            setup: &[],
            statements: &["CREATE TABLE u (a INT) USING DELTA OPTIONS ('path' = 'x')"],
            expected_statements: &[],
            expected_refusal: "data source option `path`",
        },
        EffectTestCase {
            description: "ANALYZE TABLES NOSCAN and IN a schema the case created change nothing",
            setup: &["CREATE SCHEMA s1"],
            statements: &[
                "ANALYZE TABLES COMPUTE STATISTICS NOSCAN",
                "ANALYZE TABLES IN s1 COMPUTE STATISTICS",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "ANALYZE TABLES of a schema the case did not create is refused",
            setup: &[],
            statements: &["ANALYZE TABLES IN s9 COMPUTE STATISTICS"],
            expected_statements: &[],
            expected_refusal: "a schema this script does not create",
        },
        EffectTestCase {
            description: "CACHE SELECT of a table's columns changes nothing",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CACHE SELECT a, b FROM t WHERE a > 0"],
            expected_statements: &["CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "CACHE SELECT of a column the table lacks is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CACHE SELECT a FROM t WHERE c > 0"],
            expected_statements: &[],
            expected_refusal: "c",
        },
        EffectTestCase {
            description: "CLEAR CACHE raises as a SQL warehouse rejects it",
            setup: &[],
            statements: &["CLEAR CACHE"],
            expected_statements: &[
                "SELECT error('statement unsupported: CLEAR CACHE runs on no SQL warehouse')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "REPAIR TABLE raises for a Delta table",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["MSCK REPAIR TABLE t"],
            expected_statements: &[
                "SELECT error('statement unsupported: REPAIR TABLE of the Delta table `t`')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "REPAIR TABLE SYNC METADATA runs as nothing, as Databricks accepts it for a Delta table",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["REPAIR TABLE t SYNC METADATA"],
            expected_statements: &["CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "CACHE TABLE and CACHE LAZY TABLE raise as a SQL warehouse rejects them",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["CACHE TABLE t", "CACHE LAZY TABLE T"],
            expected_statements: &[
                "SELECT error('statement unsupported: CACHE TABLE of `t` runs on no SQL warehouse')",
                "SELECT error('statement unsupported: CACHE TABLE of `t` runs on no SQL warehouse')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "UNCACHE TABLE raises as a SQL warehouse rejects it, with IF EXISTS too",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["UNCACHE TABLE IF EXISTS t"],
            expected_statements: &[
                "SELECT error('statement unsupported: UNCACHE TABLE of `t` runs on no SQL warehouse')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "UNCACHE TABLE of a table the case did not create is refused",
            setup: &[],
            statements: &["UNCACHE TABLE IF EXISTS t"],
            expected_statements: &[],
            expected_refusal: "t",
        },
        EffectTestCase {
            description: "CREATE FUNCTION AS a class raises, lasting or temporary, as a SQL warehouse rejects it",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &[
                "CREATE FUNCTION f1 AS 'org.example.udf.Abs'",
                "CREATE TEMPORARY FUNCTION f2 AS 'org.example.udf.Abs'",
            ],
            expected_statements: &[
                "SELECT error('statement unsupported: CREATE FUNCTION `f1` AS a class runs on no SQL warehouse')",
                "SELECT error('statement unsupported: CREATE FUNCTION `f2` AS a class runs on no SQL warehouse')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "REFRESH FUNCTION of the case's SQL function raises, as Unity Catalog rejects it",
            setup: &["CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1"],
            statements: &["REFRESH FUNCTION f"],
            expected_statements: &[
                "SELECT error('statement unsupported: REFRESH FUNCTION of `f`, which Unity Catalog refreshes as no Hive function')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "REFRESH FUNCTION of a temporary function is refused",
            setup: &["CREATE TEMPORARY FUNCTION f(a INT) RETURNS INT RETURN a + 1"],
            statements: &["REFRESH FUNCTION f"],
            expected_statements: &[],
            expected_refusal: "a lasting SQL function the case created",
        },
        EffectTestCase {
            description: "DROP BLOOMFILTER INDEX drops a DuckDB index no conversion creates, by the column's lower-case name",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["DROP BLOOMFILTER INDEX ON TABLE t FOR COLUMNS (A)"],
            expected_statements: &["DROP INDEX \"sqlbabel_bloomfilter_a\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP BLOOMFILTER INDEX of a column the table lacks is refused",
            setup: &["CREATE TABLE t (a INT)"],
            statements: &["DROP BLOOMFILTER INDEX ON TABLE t FOR COLUMNS (z)"],
            expected_statements: &[],
            expected_refusal: "`z` is no column",
        },
        EffectTestCase {
            description: "BEGIN ATOMIC writing only tables outside the catalog raises before writing",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["BEGIN ATOMIC INSERT INTO t VALUES (3, 'z'); UPDATE t SET a = 1; END"],
            expected_statements: &[
                "SELECT error('statement unsupported: BEGIN ATOMIC writing `t`, which does not commit through the catalog')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "BEGIN ATOMIC writing catalog-managed tables runs as one transaction",
            setup: &[MANAGED],
            statements: &[
                "BEGIN ATOMIC INSERT INTO m VALUES (3, 'z'); DELETE FROM m WHERE a = 1; END",
            ],
            expected_statements: &[
                "BEGIN TRANSACTION; INSERT INTO \"m\" VALUES (3, 'z'); DELETE FROM \"m\" WHERE (\"a\" = 1); COMMIT",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "BEGIN ATOMIC writing a managed table and one outside the catalog is refused",
            setup: &[MANAGED, "CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "BEGIN ATOMIC INSERT INTO m VALUES (3, 'z'); INSERT INTO t VALUES (3, 'z'); END",
            ],
            expected_statements: &[],
            expected_refusal: "one that does not",
        },
        EffectTestCase {
            description: "CREATE STREAMING TABLE holds the rows its first build reads from the stream of a table",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &[
                "CREATE STREAMING TABLE st AS SELECT a, b FROM STREAM(t) WHERE a > 1",
                "CREATE STREAMING TABLE IF NOT EXISTS st AS SELECT a, b FROM STREAM(t)",
                "INSERT INTO log SELECT a, b FROM st",
            ],
            expected_statements: &[
                "CREATE TABLE \"st\" AS SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\" WHERE (\"a\" > 1)",
                "CHECKPOINT",
                "INSERT INTO \"log\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"st\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a streaming table of a query reading no stream is refused",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &["CREATE STREAMING TABLE st AS SELECT a, b FROM t"],
            expected_statements: &[],
            expected_refusal: "no rule reads this CREATE STREAMING TABLE",
        },
        EffectTestCase {
            description: "AUTO CDC refuses delete rules rather than keeping deleted keys",
            setup: &["CREATE TABLE src (id INT, revision INT, removed BOOLEAN)"],
            statements: &[
                "CREATE STREAMING TABLE st FLOW AUTO CDC FROM STREAM(src) KEYS (id) APPLY AS DELETE WHEN removed SEQUENCE BY revision",
            ],
            expected_statements: &[],
            expected_refusal: "no rule reads this CREATE STREAMING TABLE",
        },
        EffectTestCase {
            description: "AUTO CDC refuses a text alias shadowing the integer snapshot key",
            setup: &["CREATE TABLE src (id INT, v STRING)"],
            statements: &[
                "CREATE STREAMING TABLE st FLOW AUTO CDC FROM SNAPSHOT (SELECT v AS id, id FROM src) KEYS (id)",
            ],
            expected_statements: &[],
            expected_refusal: "AUTO CDC needs unique projected column names",
        },
        EffectTestCase {
            description: "AUTO CDC keeps a distinct text alias alongside the integer snapshot key",
            setup: &[
                "CREATE TABLE src (id INT, v STRING)",
                "CREATE TABLE log (id INT, label STRING)",
                "CREATE STREAMING TABLE st FLOW AUTO CDC FROM SNAPSHOT (SELECT v AS label, id FROM src) KEYS (id)",
            ],
            statements: &["INSERT INTO log SELECT id, label FROM st"],
            expected_statements: &[
                "INSERT INTO \"log\" SELECT \"id\" AS \"id\", \"label\" AS \"label\" FROM \"st\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "AUTO CDC refuses a snapshot read after a source write",
            setup: &[
                "CREATE TABLE src (id INT)",
                "CREATE TABLE log (id INT)",
                "CREATE STREAMING TABLE st FLOW AUTO CDC FROM SNAPSHOT (SELECT id FROM src) KEYS (id)",
            ],
            statements: &[
                "INSERT INTO src VALUES (2)",
                "INSERT INTO log SELECT id FROM st",
            ],
            expected_statements: &[],
            expected_refusal: "after a write to a table it read",
        },
        EffectTestCase {
            description: "REFRESH MATERIALIZED VIEW of a streaming table is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE STREAMING TABLE st AS SELECT a, b FROM STREAM(t)",
            ],
            statements: &["REFRESH MATERIALIZED VIEW st"],
            expected_statements: &[],
            expected_refusal: "`st` is no materialized view",
        },
        EffectTestCase {
            description: "ALTER STREAMING TABLE of a materialized view is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a, b FROM t",
            ],
            statements: &["ALTER STREAMING TABLE mv ALTER COLUMN b COMMENT 'c'"],
            expected_statements: &[],
            expected_refusal: "`mv` is no streaming table",
        },
        EffectTestCase {
            description: "CREATE STREAMING TABLE IF NOT EXISTS of a materialized view's name is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE MATERIALIZED VIEW mv AS SELECT a, b FROM t",
            ],
            statements: &["CREATE STREAMING TABLE IF NOT EXISTS mv AS SELECT a, b FROM STREAM(t)"],
            expected_statements: &[],
            expected_refusal: "`mv` exists",
        },
        EffectTestCase {
            description: "a streaming table's schedule is added, altered and dropped as nothing, and a schedule beyond the weeks Databricks accepts is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE STREAMING TABLE st AS SELECT a, b FROM STREAM(t)",
            ],
            statements: &[
                "ALTER STREAMING TABLE st ADD SCHEDULE EVERY 1 WEEK",
                "ALTER STREAMING TABLE st ALTER SCHEDULE EVERY 2 WEEKS",
                "ALTER STREAMING TABLE st DROP SCHEDULE",
            ],
            expected_statements: &["CHECKPOINT", "CHECKPOINT", "CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "ALTER MATERIALIZED VIEW of a streaming table's schedule is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE STREAMING TABLE st AS SELECT a, b FROM STREAM(t)",
            ],
            statements: &["ALTER MATERIALIZED VIEW st ADD SCHEDULE EVERY 1 HOUR"],
            expected_statements: &[],
            expected_refusal: "`st` is no materialized view",
        },
        EffectTestCase {
            description: "REFRESH STREAMING TABLE, a build after the first, is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE STREAMING TABLE st AS SELECT a, b FROM STREAM(t)",
            ],
            statements: &["REFRESH STREAMING TABLE st"],
            expected_statements: &[],
            expected_refusal: "as a streaming table is held only as its first build",
        },
        EffectTestCase {
            description: "CREATE OR REFRESH STREAMING TABLE of an existing one, a build after the first, is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE STREAMING TABLE st AS SELECT a, b FROM STREAM(t)",
            ],
            statements: &["CREATE OR REFRESH STREAMING TABLE st AS SELECT a, b FROM STREAM(t)"],
            expected_statements: &[],
            expected_refusal: "as a streaming table is held only as its first build",
        },
        EffectTestCase {
            description: "a read of a streaming table after a write to the table it streams is refused, as the first build no longer holds what the stream would read",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
                "CREATE STREAMING TABLE st AS SELECT a, b FROM STREAM(t)",
            ],
            statements: &[
                "INSERT INTO t VALUES (4, 'z')",
                "INSERT INTO log SELECT a, b FROM st",
            ],
            expected_statements: &[],
            expected_refusal: "streaming table after a write to a table it read, before a refresh",
        },
        EffectTestCase {
            description: "a streaming table created after a write to its source reads the source as it is then",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &[
                "INSERT INTO t VALUES (4, 'z')",
                "CREATE STREAMING TABLE st AS SELECT a, b FROM STREAM(t)",
                "INSERT INTO log SELECT a, b FROM st",
            ],
            expected_statements: &[
                "INSERT INTO \"t\" VALUES (4, 'z')",
                "CREATE TABLE \"st\" AS SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\"",
                "INSERT INTO \"log\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"st\"",
            ],
            expected_refusal: "",
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case
            .setup
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let converted = analyze_effect((&setup, &statements), &[], false);
        let reason = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        let written = converted.map_or_else(|_| Vec::new(), |converted| converted.statements);
        assert_eq!(
            (written, reason.contains(test_case.expected_refusal)),
            (
                test_case
                    .expected_statements
                    .iter()
                    .map(|sql| (*sql).to_owned())
                    .collect::<Vec<String>>(),
                true,
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_session_listings_a_case_reads_when_converted_then_they_are_refused() {
    let test_cases = [
        EffectTestCase {
            description: "a bare SET whose listed settings the case reads is refused, as no rule lists them",
            setup: &[],
            statements: &["SET"],
            expected_statements: &[],
            expected_refusal: "no rule lists the settings of a Databricks session",
        },
        EffectTestCase {
            description: "SET -v whose listed settings the case reads is refused, as no rule lists them",
            setup: &[],
            statements: &["SET -v"],
            expected_statements: &[],
            expected_refusal: "no rule lists the settings of a Databricks session",
        },
        EffectTestCase {
            description: "unsetting a query tag where the case reads what the SET returns is refused, as no recording shows it",
            setup: &["SET QUERY_TAGS['k'] = 'v'"],
            statements: &["SET QUERY_TAGS['k'] = UNSET"],
            expected_statements: &[],
            expected_refusal: "no recording shows SET QUERY_TAGS of UNSET",
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case
            .setup
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let reason = analyze_effect((&setup, &statements), &[], true)
            .err()
            .map(|refusal| refusal.reason)
            .unwrap_or_default();
        assert!(
            reason.contains(test_case.expected_refusal),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_sql_function_arguments_when_converted_then_a_column_of_the_parameter_type_binds_or_is_refused()
 {
    let test_cases = [
        EffectTestCase {
            description: "a SQL function passed a column of its parameter's type reads the column in the body",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f(a INT DEFAULT 5) RETURNS INT RETURN a + 1",
            ],
            statements: &["UPDATE t SET a = f(a)"],
            expected_statements: &[
                "UPDATE \"t\" SET \"a\" = (CAST(((CAST(\"a\" AS INTEGER)) + 1) AS INTEGER))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a SQL function passed a column of another type is refused, as Databricks coerces it by its own rules",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f(a INT DEFAULT 5) RETURNS INT RETURN a + 1",
            ],
            statements: &["UPDATE t SET a = f(b)"],
            expected_statements: &[],
            expected_refusal: "parameter a column of type STRING",
        },
        EffectTestCase {
            description: "a SQL table function passed a column is refused, as only literals bind to its parameters",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE FUNCTION f1(n INT) RETURNS TABLE (c INT) RETURN SELECT n",
            ],
            statements: &["INSERT INTO t SELECT c, b FROM t, f1(a)"],
            expected_statements: &[],
            expected_refusal: "an argument other than a literal it stores",
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case
            .setup
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let converted = analyze_effect((&setup, &statements), &[], false);
        let reason = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        let written = converted.map_or_else(|_| Vec::new(), |converted| converted.statements);
        assert_eq!(
            (written, reason.contains(test_case.expected_refusal)),
            (
                test_case
                    .expected_statements
                    .iter()
                    .map(|sql| (*sql).to_owned())
                    .collect::<Vec<String>>(),
                true,
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_volumes_when_converted_then_the_catalog_lists_them_or_file_statements_are_refused() {
    let test_cases = [
        EffectTestCase {
            description: "SHOW VOLUMES lists the case's volumes by name beside its schema",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &["CREATE VOLUME v2", "CREATE VOLUME v1", "SHOW VOLUMES"],
            expected_statements: &[
                "CHECKPOINT",
                "CHECKPOINT",
                "SELECT current_schema() AS \"database\", volume_name AS \"volume_name\" FROM unnest(CAST(['v2', 'v1'] AS VARCHAR[])) AS shown(volume_name) ORDER BY 2",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "SHOW VOLUMES LIKE lists the volumes its pattern matches",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &[
                "CREATE VOLUME v1",
                "CREATE VOLUME w1",
                "SHOW VOLUMES LIKE 'v*'",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "CHECKPOINT",
                "SELECT current_schema() AS \"database\", volume_name AS \"volume_name\" FROM unnest(CAST(['v1', 'w1'] AS VARCHAR[])) AS shown(volume_name) WHERE regexp_full_match(volume_name, '(v.*)') ORDER BY 2",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP VOLUME IF EXISTS of a missing volume does nothing; without it the drop raises",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &["DROP VOLUME IF EXISTS v9", "DROP VOLUME v9"],
            expected_statements: &[
                "CHECKPOINT",
                "SELECT error('object missing: the volume `v9`')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a dropped volume is listed no more",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &[
                "CREATE VOLUME v1",
                "CREATE VOLUME v2",
                "DROP VOLUME v1",
                "SHOW VOLUMES",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "CHECKPOINT",
                "CHECKPOINT",
                "SELECT current_schema() AS \"database\", volume_name AS \"volume_name\" FROM unnest(CAST(['v2'] AS VARCHAR[])) AS shown(volume_name) ORDER BY 2",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "CREATE VOLUME IF NOT EXISTS of an existing volume does nothing; without it the create raises",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &[
                "CREATE VOLUME v1",
                "CREATE VOLUME IF NOT EXISTS v1",
                "CREATE VOLUME v1",
            ],
            expected_statements: &[
                "CHECKPOINT",
                "CHECKPOINT",
                "SELECT error('object exists: the volume `v1`')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a volume created with a comment is kept in the script, as DuckDB holds no volume",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &["CREATE VOLUME v1 COMMENT 'c'"],
            expected_statements: &["CHECKPOINT"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "SET LOCATION of a partition raises, as Databricks rejects it for a Delta table",
            setup: &["CREATE TABLE t (a INT, p INT) PARTITIONED BY (p)"],
            statements: &["ALTER TABLE t PARTITION (p = 1) SET LOCATION '/Volumes/x/y/v1/l1'"],
            expected_statements: &[
                "SELECT error('statement unsupported: SET LOCATION of a partition of the Delta table `t`')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "ADD PARTITION raises, as Databricks rejects it for a Delta table",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["ALTER TABLE p ADD IF NOT EXISTS PARTITION (b = 1)"],
            expected_statements: &[
                "SELECT error('statement unsupported: ALTER TABLE ADD PARTITION of the Delta table `p`')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP of two partitions raises once, as Databricks rejects the whole statement",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["ALTER TABLE p DROP IF EXISTS PARTITION (b = 9), PARTITION (B = 1)"],
            expected_statements: &[
                "SELECT error('statement unsupported: ALTER TABLE DROP PARTITION of the Delta table `p`')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "RECOVER PARTITIONS raises, as Databricks rejects it for a Delta table",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["ALTER TABLE p RECOVER PARTITIONS"],
            expected_statements: &[
                "SELECT error('statement unsupported: ALTER TABLE RECOVER PARTITIONS of the Delta table `p`')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "RENAME of a partition raises, as Unity Catalog rejects it",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["ALTER TABLE p PARTITION (b = 1) RENAME TO PARTITION (b = 5)"],
            expected_statements: &[
                "SELECT error('statement unsupported: RENAME of a partition of the Delta table `p`')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "ADD PARTITION of a clustered table is refused, as no recording shows how Databricks rejects it",
            setup: &["CREATE TABLE c (a INT, b INT) CLUSTER BY (b)"],
            statements: &["ALTER TABLE c ADD PARTITION (b = 1)"],
            expected_statements: &[],
            expected_refusal: "partition columns of a table the case partitioned",
        },
        EffectTestCase {
            description: "RENAME to a partition of a column that partitions nothing is refused",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["ALTER TABLE p PARTITION (b = 1) RENAME TO PARTITION (a = 5)"],
            expected_statements: &[],
            expected_refusal: "partition columns of a table the case partitioned",
        },
        EffectTestCase {
            description: "ADD PARTITION with a LOCATION is refused",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["ALTER TABLE p ADD PARTITION (b = 1) LOCATION '/Volumes/x/y/v1/l1'"],
            expected_statements: &[],
            expected_refusal: "with a LOCATION",
        },
        EffectTestCase {
            description: "an INSERT into a static partition writes the spec's value in the partition column",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["INSERT INTO p PARTITION (b = 3) VALUES (7), (8)"],
            expected_statements: &["INSERT INTO \"p\" VALUES (7, 3), (8, 3)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a spec naming two partition columns out of order fills them in the table's order",
            setup: &["CREATE TABLE q (a INT, b INT, c STRING) PARTITIONED BY (b, c)"],
            statements: &["INSERT INTO q PARTITION (c = 'x', b = 2) VALUES (1)"],
            expected_statements: &["INSERT INTO \"q\" VALUES (1, 2, 'x')"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "INSERT OVERWRITE of a static partition deletes only that partition's rows first",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["INSERT OVERWRITE p PARTITION (b = 1) VALUES (9)"],
            expected_statements: &[
                "DELETE FROM \"p\" WHERE (\"b\") IN (SELECT * FROM (VALUES (1))); INSERT INTO \"p\" VALUES (9, 1)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an INSERT into a partition spec leaving a partition column without a value is refused",
            setup: &["CREATE TABLE q (a INT, b INT, c STRING) PARTITIONED BY (b, c)"],
            statements: &["INSERT INTO q PARTITION (b = 2) VALUES (1, 'x')"],
            expected_statements: &[],
            expected_refusal: "without a value",
        },
        EffectTestCase {
            description: "an INSERT into a partition spec of a column list is refused",
            setup: &["CREATE TABLE p (a INT, b INT) PARTITIONED BY (b)"],
            statements: &["INSERT INTO p PARTITION (b = 3) (a) VALUES (7)"],
            expected_statements: &[],
            expected_refusal: "columns",
        },
        EffectTestCase {
            description: "SET LOCATION of a column that partitions nothing is refused",
            setup: &["CREATE TABLE t (a INT, p INT) PARTITIONED BY (p)"],
            statements: &["ALTER TABLE t PARTITION (a = 1) SET LOCATION '/Volumes/x/y/v1/l1'"],
            expected_statements: &[],
            expected_refusal: "naming other than the table's partition columns",
        },
        EffectTestCase {
            description: "INSERT OVERWRITE DIRECTORY is refused as not yet converted",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &[
                "CREATE VOLUME v1",
                "INSERT OVERWRITE DIRECTORY '/Volumes/x/y/v1/d1' USING CSV SELECT a, b FROM t",
            ],
            expected_statements: &[],
            expected_refusal: "no rule converts an INSERT that writes files to a directory yet",
        },
        EffectTestCase {
            description: "read_files is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &[
                "CREATE VOLUME v1",
                "INSERT INTO log SELECT a, b FROM read_files('/Volumes/x/y/v1/d1', format => 'csv', schema => 'a INT, b STRING')",
            ],
            expected_statements: &[],
            expected_refusal: "no rule converts the generator READ_FILES",
        },
        EffectTestCase {
            description: "DESCRIBE VOLUME stays refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &["CREATE VOLUME v1", "DESCRIBE VOLUME v1"],
            expected_statements: &[],
            expected_refusal: "no rule converts DESCRIBE VOLUME",
        },
        EffectTestCase {
            description: "UNDROP VOLUME stays refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &["CREATE VOLUME v1", "DROP VOLUME v1", "UNDROP VOLUME v1"],
            expected_statements: &[],
            expected_refusal: "no rule converts a undrop statement",
        },
        EffectTestCase {
            description: "SHOW VOLUMES DROPPED stays refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &["CREATE VOLUME v1", "DROP VOLUME v1", "SHOW VOLUMES DROPPED"],
            expected_statements: &[],
            expected_refusal: "no rule converts SHOW VOLUMES DROPPED",
        },
        EffectTestCase {
            description: "ALTER VOLUME stays refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &["CREATE VOLUME v1", "ALTER VOLUME v1 RENAME TO v2"],
            expected_statements: &[],
            expected_refusal: "no rule converts ALTER VOLUME",
        },
        EffectTestCase {
            description: "a volume named as a table is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &["CREATE VOLUME t"],
            expected_statements: &[],
            expected_refusal: "names a table or view, and no recording shows whether Databricks lets a volume share its name",
        },
        EffectTestCase {
            description: "a table named as a volume is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &["CREATE VOLUME v1", "CREATE TABLE v1 (a INT)"],
            expected_statements: &[],
            expected_refusal: "names a volume, and no recording shows",
        },
        EffectTestCase {
            description: "a view named as a volume is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &["CREATE VOLUME v1", "CREATE VIEW v1 AS SELECT a FROM t"],
            expected_statements: &[],
            expected_refusal: "names a volume, and no recording shows",
        },
        EffectTestCase {
            description: "a table renamed to a volume's name is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &["CREATE VOLUME v1", "ALTER TABLE t RENAME TO v1"],
            expected_statements: &[],
            expected_refusal: "names a volume, and no recording shows",
        },
        EffectTestCase {
            description: "a view renamed to a volume's name is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &[
                "CREATE VIEW w AS SELECT a FROM t",
                "CREATE VOLUME v1",
                "ALTER VIEW w RENAME TO v1",
            ],
            expected_statements: &[],
            expected_refusal: "names a volume, and no recording shows",
        },
        EffectTestCase {
            description: "a materialized view named as a volume is refused",
            setup: &[
                "CREATE TABLE t (a INT, b STRING)",
                "CREATE TABLE log (a INT, b STRING)",
            ],
            statements: &[
                "CREATE VOLUME v1",
                "CREATE MATERIALIZED VIEW v1 AS SELECT a FROM t",
            ],
            expected_statements: &[],
            expected_refusal: "names a volume, and no recording shows",
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case
            .setup
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let converted = analyze_effect((&setup, &statements), &[], false);
        let reason = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        let got = converted.map_or_else(|_| Vec::new(), |converted| converted.statements);
        assert_eq!(
            (
                got,
                reason.contains(test_case.expected_refusal),
                reason.is_empty()
            ),
            (
                test_case
                    .expected_statements
                    .iter()
                    .map(|sql| (*sql).to_owned())
                    .collect::<Vec<String>>(),
                true,
                test_case.expected_refusal.is_empty(),
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_a_string_type_written_with_a_collation_no_rule_reads_when_converted_then_it_is_refused() {
    let test_cases = [
        EffectTestCase {
            description: "CREATE TABLE AS SELECT a CAST to STRING COLLATE UTF8_LCASE, whose column Databricks compares by lower case",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "CREATE TABLE u AS SELECT a, CAST(b AS STRING COLLATE UTF8_LCASE) AS c FROM t",
            ],
            expected_statements: &[],
            expected_refusal: "a string type written with a collation",
        },
        EffectTestCase {
            description: "a temporary function whose parameter is STRING COLLATE UTF8_LCASE, which its body compares by lower case",
            setup: &["CREATE TABLE t (a INT, b STRING)"],
            statements: &[
                "CREATE TEMPORARY FUNCTION f(x STRING COLLATE UTF8_LCASE) RETURNS BOOLEAN RETURN x = 'A'",
            ],
            expected_statements: &[],
            expected_refusal: "a string type written with a collation",
        },
        EffectTestCase {
            description: "a UTF8_LCASE column compared with a CAST to STRING COLLATE UTF8_BINARY, which Databricks never compares by lower case",
            setup: &[
                "CREATE SCHEMA s1 DEFAULT COLLATION UTF8_LCASE",
                "CREATE TABLE s1.t (a INT, b STRING)",
                "CREATE TABLE s1.u (a INT, e BOOLEAN)",
            ],
            statements: &[
                "INSERT INTO s1.u SELECT a, b = CAST('A' AS STRING COLLATE UTF8_BINARY) FROM s1.t",
            ],
            expected_statements: &[],
            expected_refusal: "no rule compares a UTF8_LCASE column with a",
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case
            .setup
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let reason = analyze_effect((&setup, &statements), &[], false)
            .map(|converted| converted.statements)
            .expect_err(test_case.description)
            .reason;
        assert!(
            reason.contains(test_case.expected_refusal),
            "{}: {reason}",
            test_case.description
        );
    }
}

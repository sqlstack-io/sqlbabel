//! PostgreSQL effect statements converted to DuckDB, and the ones refused.

use crate::postgres::analysis::main::analyze_effect::analyze_effect;
use crate::postgres::conversion::tests::test_types::{EffectRefusalTestCase, EffectTestCase};

#[test]
fn given_effect_statements_when_converted_then_duckdb_runs_them_alike_or_they_are_refused() {
    let test_cases = [
        EffectTestCase {
            description: "a serial's sequence is created before its table, and the column draws from it",
            setup: &["CREATE TABLE t (a serial, b text)"],
            statements: &["INSERT INTO t (b) VALUES ('p'), ('q')"],
            expected_statements: &["INSERT INTO \"t\" (\"b\") VALUES ('p'), ('q')"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "jsonb_populate_recordset of a literal array fills the row type of the script's table, each member read by its column's type at convert time",
            setup: &["CREATE TABLE t (a integer, b text)"],
            statements: &[
                "INSERT INTO t SELECT * FROM jsonb_populate_recordset(NULL::t, '[{\"a\":\" 7\"},{\"b\":\"x\"}]')",
            ],
            expected_statements: &[
                "INSERT INTO \"t\" SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM (VALUES (7, CAST(NULL AS VARCHAR)), (CAST(NULL AS INTEGER), 'x')) AS \"jsonb_populate_recordset\"(\"a\", \"b\")",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "jsonb_populate_record_valid of a literal object folds at convert time when each member reads as its column, a nested value reading as text",
            setup: &[
                "CREATE TABLE t (a integer, b text)",
                "CREATE TABLE r (a integer, v boolean)",
            ],
            statements: &[
                "INSERT INTO r SELECT a, jsonb_populate_record_valid(NULL::t, '{\"a\":\" 7\",\"b\":[1]}') FROM t",
            ],
            expected_statements: &[
                "INSERT INTO \"r\" SELECT \"a\" AS \"a\", TRUE AS \"c2\" FROM \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "jsonb_populate_record_valid of a literal that is no object is false where PostgreSQL reads it as jsonb",
            setup: &[
                "CREATE TABLE t (a integer, b text)",
                "CREATE TABLE r (a integer, v boolean)",
            ],
            statements: &[
                "INSERT INTO r SELECT a, jsonb_populate_record_valid(NULL::t, '5') FROM t",
            ],
            expected_statements: &[
                "INSERT INTO \"r\" SELECT \"a\" AS \"a\", FALSE AS \"c2\" FROM \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a MERGE into a table with a column named rowid, which hides the row identity the check for a second match reads",
            setup: &[
                "CREATE TABLE t (rowid integer, a integer, b text)",
                "CREATE TABLE s (a integer, b text)",
            ],
            statements: &["MERGE INTO t USING s ON t.a = s.a WHEN MATCHED THEN UPDATE SET b = s.b"],
            expected_statements: &[],
            expected_refusal: "a MERGE target with a column named rowid",
        },
        EffectTestCase {
            description: "a MERGE whose source advances a sequence, which checking for a second match would advance again",
            setup: &[
                "CREATE TABLE t (a bigint, b text)",
                "CREATE TABLE s (a bigint)",
                "CREATE SEQUENCE q",
            ],
            statements: &[
                "MERGE INTO t USING (SELECT a, nextval('q') AS n FROM s) AS u ON t.a = u.a \
                 WHEN MATCHED THEN UPDATE SET b = CAST(u.n AS text)",
            ],
            expected_statements: &[],
            expected_refusal: "advance a sequence",
        },
        EffectTestCase {
            description: "a MERGE whose ON condition advances a sequence, which checking for a second match would advance again",
            setup: &[
                "CREATE TABLE t (a bigint, b text)",
                "CREATE TABLE s (a bigint)",
                "CREATE SEQUENCE q",
            ],
            statements: &[
                "MERGE INTO t USING s ON t.a = s.a AND nextval('q') > 0 WHEN MATCHED THEN UPDATE SET b = 'u'",
            ],
            expected_statements: &[],
            expected_refusal: "advance a sequence",
        },
        EffectTestCase {
            description: "a MERGE whose MATCHED condition advances a sequence, which checking for a second match would advance again",
            setup: &[
                "CREATE TABLE t (a bigint, b text)",
                "CREATE TABLE s (a bigint)",
                "CREATE SEQUENCE q",
            ],
            statements: &[
                "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED AND nextval('q') > 0 THEN UPDATE SET b = 'u'",
            ],
            expected_statements: &[],
            expected_refusal: "advance a sequence",
        },
        EffectTestCase {
            description: "a MERGE from a view that advances a sequence, which checking for a second match would read again",
            setup: &[
                "CREATE TABLE t (a bigint, b text)",
                "CREATE TABLE s (a bigint)",
                "CREATE SEQUENCE q",
                "CREATE VIEW v AS SELECT a, nextval('q') AS n FROM s",
            ],
            statements: &[
                "MERGE INTO t USING v ON t.a = v.a WHEN MATCHED THEN UPDATE SET b = CAST(v.n AS text)",
            ],
            expected_statements: &[],
            expected_refusal: "advance a sequence",
        },
        EffectTestCase {
            description: "a MERGE whose source advances a sequence but whose matches only insert or do nothing needs no check",
            setup: &[
                "CREATE TABLE t (a bigint, b text)",
                "CREATE TABLE s (a bigint)",
                "CREATE SEQUENCE q",
            ],
            statements: &[
                "MERGE INTO t USING (SELECT a, nextval('q') AS n FROM s) AS u ON t.a = u.a \
                 WHEN MATCHED THEN DO NOTHING WHEN NOT MATCHED THEN INSERT VALUES (u.a, 'n')",
            ],
            expected_statements: &[
                "MERGE INTO \"t\" USING (SELECT \"a\" AS \"a\", nextval('q') AS \"n\" FROM \"s\") AS \"u\" ON (\"t\".\"a\" = \"u\".\"a\") WHEN MATCHED THEN DO NOTHING WHEN NOT MATCHED THEN INSERT VALUES (\"u\".\"a\", 'n')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "jsonb_populate_record_valid of a literal that is no object and that PostgreSQL's jsonb input rejects",
            setup: &[
                "CREATE TABLE t (a integer, b text)",
                "CREATE TABLE r (a integer, v boolean)",
            ],
            statements: &[
                "INSERT INTO r SELECT a, jsonb_populate_record_valid(NULL::t, '\"\\u0000\"') FROM t",
            ],
            expected_statements: &[],
            expected_refusal: "no rule holds this jsonb value as written",
        },
        EffectTestCase {
            description: "an enum type is created with its labels in order and dropped",
            setup: &[],
            statements: &[
                "CREATE TYPE mood AS ENUM ('sad', 'it''s ok', '')",
                "DROP TYPE mood",
                "DROP TYPE IF EXISTS mood",
            ],
            expected_statements: &[
                "CREATE TYPE \"mood\" AS ENUM ('sad', 'it''s ok', '')",
                "DROP TYPE \"mood\"",
                "DROP TYPE IF EXISTS \"mood\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a repeated enum label, which PostgreSQL rejects with an error DuckDB does not give",
            setup: &[],
            statements: &["CREATE TYPE mood AS ENUM ('a', 'a')"],
            expected_statements: &[],
            expected_refusal: "repeated or overlong enum label",
        },
        EffectTestCase {
            description: "a type named like a table, whose row type PostgreSQL already holds",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &["CREATE TYPE t AS ENUM ('a')"],
            expected_statements: &[],
            expected_refusal: "a second type named `t`",
        },
        EffectTestCase {
            description: "a range type named like a built-in function, whose call PostgreSQL may resolve to pg_catalog's function before the constructor",
            setup: &[],
            statements: &["CREATE TYPE lower AS RANGE (subtype = float8)"],
            expected_statements: &[],
            expected_refusal: "built-in type or function",
        },
        EffectTestCase {
            description: "a range type named like a built-in type, which an unqualified cast reads as pg_catalog's type",
            setup: &[],
            statements: &["CREATE TYPE point AS RANGE (subtype = float8)"],
            expected_statements: &[],
            expected_refusal: "built-in type or function",
        },
        EffectTestCase {
            description: "a table named like a type, which PostgreSQL refuses",
            setup: &["CREATE TYPE mood AS ENUM ('a')"],
            statements: &["CREATE TABLE mood (a integer)"],
            expected_statements: &[],
            expected_refusal: "named like the type `mood`",
        },
        EffectTestCase {
            description: "a type the script did not create, dropped without IF EXISTS",
            setup: &[],
            statements: &["DROP TYPE mood"],
            expected_statements: &[],
            expected_refusal: "only an enum or composite type the script created",
        },
        EffectTestCase {
            description: "SET NAMES and SET client_encoding to a name PostgreSQL reads as UTF-8 run nothing",
            setup: &[],
            statements: &[
                "SET NAMES 'utf8'",
                "SET client_encoding = 'Unicode'",
                "SET client_encoding TO 'UTF-8'",
            ],
            expected_statements: &[
                "SET VARIABLE sqlbabel_skipped = 'SET client_encoding'",
                "SET VARIABLE sqlbabel_skipped = 'SET client_encoding'",
                "SET VARIABLE sqlbabel_skipped = 'SET client_encoding'",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "another client encoding is refused",
            setup: &[],
            statements: &["SET NAMES 'LATIN1'"],
            expected_statements: &[],
            expected_refusal: "no rule converts this client encoding",
        },
        EffectTestCase {
            description: "the default client encoding, which the profile does not pin, is refused",
            setup: &[],
            statements: &["SET client_encoding TO DEFAULT"],
            expected_statements: &[],
            expected_refusal: "no rule converts this client encoding",
        },
        EffectTestCase {
            description: "RELEASE releases the savepoints set after the one it names too",
            setup: &[],
            statements: &[
                "BEGIN",
                "SAVEPOINT a",
                "SAVEPOINT b",
                "RELEASE a",
                "RELEASE b",
            ],
            expected_statements: &[],
            expected_refusal: "releasing `b`",
        },
        EffectTestCase {
            description: "a savepoint set again after its release may be released again",
            setup: &[],
            statements: &[
                "BEGIN",
                "SAVEPOINT a",
                "RELEASE SAVEPOINT a",
                "SAVEPOINT a",
                "RELEASE a",
                "COMMIT",
            ],
            expected_statements: &[
                "BEGIN TRANSACTION",
                "SET VARIABLE sqlbabel_skipped = 'SAVEPOINT'",
                "SET VARIABLE sqlbabel_skipped = 'RELEASE SAVEPOINT'",
                "SET VARIABLE sqlbabel_skipped = 'SAVEPOINT'",
                "SET VARIABLE sqlbabel_skipped = 'RELEASE SAVEPOINT'",
                "COMMIT",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a savepoint ends with its transaction",
            setup: &[],
            statements: &["BEGIN", "SAVEPOINT a", "COMMIT", "BEGIN", "RELEASE a"],
            expected_statements: &[],
            expected_refusal: "releasing `a`",
        },
        EffectTestCase {
            description: "SAVEPOINT outside a transaction is a PostgreSQL error",
            setup: &[],
            statements: &["SAVEPOINT a"],
            expected_statements: &[],
            expected_refusal: "outside a transaction block",
        },
        EffectTestCase {
            description: "a ROLLBACK TO later in the script refuses the SAVEPOINT before it",
            setup: &[],
            statements: &[
                "BEGIN",
                "SAVEPOINT a",
                "COMMIT",
                "BEGIN",
                "SAVEPOINT b",
                "ROLLBACK TO b",
            ],
            expected_statements: &[],
            expected_refusal: "rolls back to a savepoint",
        },
        EffectTestCase {
            description: "DISCARD PLANS and DISCARD TEMP run nothing",
            setup: &[],
            statements: &["DISCARD PLANS", "DISCARD TEMP"],
            expected_statements: &[
                "SET VARIABLE sqlbabel_skipped = 'DISCARD PLANS'",
                "SET VARIABLE sqlbabel_skipped = 'DISCARD TEMP'",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DISCARD ALL resets the settings and deallocates the prepared statements",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &["PREPARE p AS SELECT a FROM t", "DISCARD ALL"],
            expected_statements: &[
                "PREPARE \"p\" AS SELECT \"a\" AS \"a\" FROM \"t\"",
                "SET TimeZone = 'UTC'; SET search_path = 'main'; DEALLOCATE \"p\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a type created in a rolled-back transaction is gone after it",
            setup: &[],
            statements: &[
                "BEGIN",
                "CREATE TYPE mood AS ENUM ('a')",
                "ROLLBACK",
                "DROP TYPE mood",
            ],
            expected_statements: &[],
            expected_refusal: "only an enum or composite type the script created",
        },
        EffectTestCase {
            description: "a composite type is a struct type of the same attributes in order",
            setup: &[],
            statements: &[
                "CREATE TYPE pt AS (x integer, \"Y\" numeric(10, 2), z text)",
                "DROP TYPE pt",
            ],
            expected_statements: &[
                "CREATE TYPE \"pt\" AS STRUCT(\"x\" INTEGER, \"Y\" DECIMAL(10, 2), \"z\" VARCHAR)",
                "DROP TYPE \"pt\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a composite attribute of a type DuckDB's struct would not read back as PostgreSQL writes it is refused",
            setup: &[],
            statements: &["CREATE TYPE pt AS (x time)"],
            expected_statements: &[],
            expected_refusal: "no rule holds a composite attribute",
        },
        EffectTestCase {
            description: "a composite type named like an enum type, which PostgreSQL refuses, is refused",
            setup: &["CREATE TYPE pt AS ENUM ('a')"],
            statements: &["CREATE TYPE pt AS (x integer)"],
            expected_statements: &[],
            expected_refusal: "a second type named `pt`",
        },
        EffectTestCase {
            description: "an update reads the row before it",
            setup: &["CREATE TABLE t (a integer, b text)"],
            statements: &["UPDATE t SET b = b || 'z' WHERE a > 1"],
            expected_statements: &["UPDATE \"t\" SET \"b\" = (\"b\" || 'z') WHERE (\"a\" > 1)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a prepared insert's parameter takes its column's type, and EXECUTE stores a whole number",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &["PREPARE p AS INSERT INTO t VALUES ($1)", "EXECUTE p(5)"],
            expected_statements: &[
                "PREPARE \"p\" AS INSERT INTO \"t\" VALUES ($1)",
                "EXECUTE \"p\"(5)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a widening type change and a constant default keep every value",
            setup: &["CREATE TABLE t (a smallint)"],
            statements: &[
                "ALTER TABLE t ALTER COLUMN a TYPE bigint",
                "ALTER TABLE t ADD COLUMN b integer DEFAULT 7",
            ],
            expected_statements: &[
                "ALTER TABLE \"t\" ALTER COLUMN \"a\" SET DATA TYPE BIGINT",
                "ALTER TABLE \"t\" ADD COLUMN \"b\" INTEGER DEFAULT 7",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a zone name both read alike is set",
            setup: &[],
            statements: &["SET TimeZone = 'Europe/Paris'", "RESET TimeZone"],
            expected_statements: &["SET TimeZone = 'Europe/Paris'", "SET TimeZone = 'UTC'"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "SHOW TimeZone returns the zone in a text column named as PostgreSQL names it",
            setup: &[],
            statements: &["SET TimeZone = 'Europe/Paris'", "SHOW timezone"],
            expected_statements: &[
                "SET TimeZone = 'Europe/Paris'",
                "SELECT current_setting('TimeZone') AS \"TimeZone\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "MERGE RETURNING merge_action() and the target's columns returns DuckDB's merge_action column",
            setup: &[
                "CREATE TABLE t (a integer, b text)",
                "CREATE TABLE s (a integer, b text)",
            ],
            statements: &[
                "MERGE INTO t AS d USING s ON d.a = s.a WHEN MATCHED THEN DELETE WHEN NOT MATCHED THEN INSERT VALUES (s.a, s.b) RETURNING merge_action(), d.a",
            ],
            expected_statements: &[
                "MERGE INTO \"t\" AS \"d\" USING \"s\" ON ((\"d\".\"a\" = \"s\".\"a\")) AND (SELECT CASE WHEN EXISTS (SELECT 1 FROM \"t\" AS \"d\" JOIN \"s\" ON ((\"d\".\"a\" = \"s\".\"a\")) GROUP BY \"d\".rowid HAVING count(*) > 1) THEN CAST(error('MERGE INTO command cannot affect the same target row more than once') AS BOOLEAN) ELSE true END) WHEN MATCHED THEN DELETE WHEN NOT MATCHED THEN INSERT VALUES (\"s\".\"a\", \"s\".\"b\") RETURNING merge_action, \"d\".\"a\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a polymorphic function is held in the catalog and each call converts inline with the type its arguments resolve",
            setup: &[
                "CREATE FUNCTION f(x anyarray) RETURNS anyelement LANGUAGE sql AS 'SELECT x[2]'",
                "CREATE TABLE t (a integer)",
            ],
            statements: &["INSERT INTO t SELECT f(ARRAY[3, 4])"],
            expected_statements: &[
                "INSERT INTO \"t\" SELECT list_transform([{'a1': [3, 4]}], lambda routine_arguments: routine_arguments['a1'][2])[1] AS \"c1\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an anyenum function compares enum values by their labels' positions, and a label the type lacks raises as PostgreSQL does",
            setup: &[
                "CREATE TYPE mood AS ENUM ('sad', 'ok', 'happy')",
                "CREATE FUNCTION later(x anyenum, y anyenum) RETURNS boolean LANGUAGE sql AS 'SELECT x > y'",
                "CREATE TABLE t (r text)",
            ],
            statements: &[
                "INSERT INTO t VALUES (later('happy'::mood, 'sad'::mood)::text), (CAST('meh' AS mood)::text)",
            ],
            expected_statements: &[
                "INSERT INTO \"t\" VALUES (CAST(list_transform([{'a1': {'position': 3, 'label': 'happy'}, 'a2': {'position': 1, 'label': 'sad'}}], lambda routine_arguments: (routine_arguments['a1'] > routine_arguments['a2']))[1] AS VARCHAR)), (CAST(error('argument rejected: invalid input value for enum mood: \"meh\"') AS STRUCT(position INTEGER, label VARCHAR))['label'])",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "anyenum given an integer, which PostgreSQL finds no function for, is refused",
            setup: &["CREATE FUNCTION f(x anyenum) RETURNS text LANGUAGE sql AS 'SELECT x::text'"],
            statements: &["SELECT f(5) AS r"],
            expected_statements: &[],
            expected_refusal: "PostgreSQL has no f of INT4",
        },
        EffectTestCase {
            description: "an enum value as a result column, whose type name the result carries, is refused",
            setup: &["CREATE TYPE mood AS ENUM ('sad', 'ok')"],
            statements: &["SELECT 'ok'::mood AS r"],
            expected_statements: &[],
            expected_refusal: "no rule returns a value of an enum type",
        },
        EffectTestCase {
            description: "values of two enum types compared, which PostgreSQL has no operator for, are refused",
            setup: &[
                "CREATE TYPE mood AS ENUM ('sad', 'ok')",
                "CREATE TYPE size AS ENUM ('s', 'm')",
                "CREATE TABLE t (r text)",
            ],
            statements: &["INSERT INTO t VALUES (('ok'::mood = 's'::size)::text)"],
            expected_statements: &[],
            expected_refusal: "PostgreSQL resolves no one type",
        },
        EffectTestCase {
            description: "anynonarray given an array, which PostgreSQL finds no function for, is refused",
            setup: &[
                "CREATE FUNCTION f(x anynonarray) RETURNS anynonarray LANGUAGE sql AS 'SELECT x'",
            ],
            statements: &["SELECT f(ARRAY[1])"],
            expected_statements: &[],
            expected_refusal: "PostgreSQL has no f of _INT4",
        },
        EffectTestCase {
            description: "a polymorphic argument PostgreSQL types from an untyped literal is refused",
            setup: &[
                "CREATE FUNCTION f(x anyelement) RETURNS anyelement LANGUAGE sql AS 'SELECT x'",
            ],
            statements: &["SELECT f('q')"],
            expected_statements: &[],
            expected_refusal: "untyped literal or NULL",
        },
        EffectTestCase {
            description: "a polymorphic function keeps its declared result type, cast as PostgreSQL's assignment does",
            setup: &[
                "CREATE FUNCTION f(x anyelement, y anyelement) RETURNS boolean LANGUAGE sql AS 'SELECT x = y'",
                "CREATE TABLE t (b boolean)",
            ],
            statements: &["INSERT INTO t SELECT f(3, 4)"],
            expected_statements: &[
                "INSERT INTO \"t\" SELECT list_transform([{'a1': 3, 'a2': 4}], lambda routine_arguments: (routine_arguments['a1'] = routine_arguments['a2']))[1] AS \"c1\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a void function evaluates its body, so its errors still raise, and returns NULL",
            setup: &[],
            statements: &[
                "CREATE FUNCTION v(a integer) RETURNS void LANGUAGE sql AS 'SELECT 10 / a'",
                "SELECT v(2) AS r",
            ],
            expected_statements: &[
                "CREATE MACRO \"v\"(\"a\" INTEGER) AS CAST(list_filter([(10 // \"a\")], lambda x: false)[1] AS VARCHAR)",
                "SELECT \"v\"(2) AS \"r\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a function returning record is a table macro, read in FROM with its column definition list and each column cast as PostgreSQL's assignment does",
            setup: &["CREATE TABLE t (x integer, y bigint)"],
            statements: &[
                "CREATE FUNCTION r(a integer) RETURNS record LANGUAGE sql STRICT AS 'SELECT a, a + 1'",
                "INSERT INTO t SELECT * FROM r(1) AS d(x integer, y bigint)",
            ],
            expected_statements: &[
                "CREATE MACRO \"r\"(\"a\" INTEGER) AS TABLE SELECT CASE WHEN \"a\" IS NULL THEN NULL ELSE \"a\" END AS \"c1\", CASE WHEN \"a\" IS NULL THEN NULL ELSE (\"a\" + 1) END AS \"c2\"",
                "INSERT INTO \"t\" SELECT \"x\" AS \"x\", \"y\" AS \"y\" FROM (SELECT \"c1\" AS \"x\", CAST(\"c2\" AS BIGINT) AS \"y\" FROM \"r\"(1)) AS \"d\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a column definition list of another width than the body's, which PostgreSQL rejects, is refused",
            setup: &[
                "CREATE FUNCTION r(a integer) RETURNS record LANGUAGE sql AS 'SELECT a, a + 1'",
            ],
            statements: &["SELECT * FROM r(1) AS d(x integer)"],
            expected_statements: &[],
            expected_refusal: "return type mismatch",
        },
        EffectTestCase {
            description: "a record value outside FROM, which PostgreSQL writes as its parenthesised fields, is refused",
            setup: &[
                "CREATE FUNCTION r(a integer) RETURNS record LANGUAGE sql AS 'SELECT a, a + 1'",
            ],
            statements: &["SELECT r(1)"],
            expected_statements: &[],
            expected_refusal: "no rule converts a record value",
        },
        EffectTestCase {
            description: "SET SCHEMA puts a table created after it in that schema, until RESET returns to public",
            setup: &["CREATE SCHEMA sc"],
            statements: &[
                "SET SCHEMA 'sc'",
                "CREATE TABLE u (n integer)",
                "RESET search_path",
                "CREATE TABLE v (n integer)",
            ],
            expected_statements: &[
                "SET search_path = 'sc'",
                "CREATE TABLE \"sc\".\"u\" (\"n\" INTEGER)",
                "SET search_path = 'main'",
                "CREATE TABLE \"v\" (\"n\" INTEGER)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a query under a changed search path, whose names PostgreSQL resolves there alone while DuckDB also searches main, is refused",
            setup: &["CREATE SCHEMA sc", "CREATE TABLE t (n integer)"],
            statements: &["SET search_path TO sc", "SELECT n FROM t"],
            expected_statements: &[],
            expected_refusal: "under a changed search path",
        },
        EffectTestCase {
            description: "a search path naming a schema the script did not create is refused",
            setup: &[],
            statements: &["SET search_path TO elsewhere, public"],
            expected_statements: &[],
            expected_refusal: "naming `elsewhere`",
        },
        EffectTestCase {
            description: "SHOW of a setting PostgreSQL writes in its own words is refused",
            setup: &[],
            statements: &["SHOW search_path"],
            expected_statements: &[],
            expected_refusal: "no rule converts SHOW of the setting `search_path`",
        },
        EffectTestCase {
            description: "statement_timestamp() in autocommit is the statement's own transaction start",
            setup: &["CREATE TABLE t (a boolean)"],
            statements: &["INSERT INTO t SELECT statement_timestamp() IS NOT NULL"],
            expected_statements: &["INSERT INTO \"t\" SELECT (now() IS NOT NULL) AS \"c1\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "statement_timestamp() inside an explicit transaction advances in PostgreSQL alone",
            setup: &["CREATE TABLE t (a boolean)"],
            statements: &[
                "BEGIN",
                "INSERT INTO t SELECT statement_timestamp() IS NOT NULL",
                "COMMIT",
            ],
            expected_statements: &[],
            expected_refusal: "no rule converts statement_timestamp inside an explicit transaction",
        },
        EffectTestCase {
            description: "statement_timestamp() in a prepared statement of a script that opens a transaction, which EXECUTE may run inside it",
            setup: &["CREATE TABLE t (a boolean)"],
            statements: &[
                "PREPARE p AS INSERT INTO t SELECT statement_timestamp() IS NOT NULL",
                "BEGIN",
                "EXECUTE p",
                "COMMIT",
            ],
            expected_statements: &[],
            expected_refusal: "kept by a prepared statement, view or definition of a script that opens one",
        },
        EffectTestCase {
            description: "statement_timestamp() in a view of a script that opens a transaction, which a read may reach inside it",
            setup: &["CREATE TABLE t (a boolean)"],
            statements: &[
                "CREATE VIEW v AS SELECT statement_timestamp() IS NOT NULL AS s",
                "BEGIN",
                "INSERT INTO t SELECT s FROM v",
                "COMMIT",
            ],
            expected_statements: &[],
            expected_refusal: "kept by a prepared statement, view or definition of a script that opens one",
        },
        EffectTestCase {
            description: "statement_timestamp() in a prepared statement of a script that opens no transaction converts",
            setup: &["CREATE TABLE t (a boolean)"],
            statements: &[
                "PREPARE p AS INSERT INTO t SELECT statement_timestamp() IS NOT NULL",
                "EXECUTE p",
            ],
            expected_statements: &[
                "PREPARE \"p\" AS INSERT INTO \"t\" SELECT (now() IS NOT NULL) AS \"c1\"",
                "EXECUTE \"p\"()",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "RESET ALL returns the time zone and search path to the profile's own",
            setup: &[],
            statements: &["RESET ALL"],
            expected_statements: &["SET TimeZone = 'UTC'; SET search_path = 'main'"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a fraction stored in an integer column rounds in PostgreSQL",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &["INSERT INTO t VALUES (1.5)"],
            expected_statements: &[],
            expected_refusal: "assignment cast",
        },
        EffectTestCase {
            description: "a list of tables drops one at a time, each named, so none fails after another dropped",
            setup: &["CREATE TABLE t (a integer)", "CREATE TABLE u (a integer)"],
            statements: &["DROP TABLE t, u"],
            expected_statements: &["DROP TABLE \"t\"; DROP TABLE \"u\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a list naming an unknown table without IF EXISTS is refused, as DuckDB would drop the first",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &["DROP TABLE t, u"],
            expected_statements: &[],
            expected_refusal: "this script doesn't define table `u`",
        },
        EffectTestCase {
            description: "dropping a table a view may read is refused, as PostgreSQL refuses and DuckDB drops it",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE VIEW v AS SELECT a FROM t",
            ],
            statements: &["DROP TABLE t"],
            expected_statements: &[],
            expected_refusal: "a view may depend",
        },
        EffectTestCase {
            description: "TRUNCATE of two tables is one DuckDB TRUNCATE each",
            setup: &["CREATE TABLE t (a integer)", "CREATE TABLE u (a integer)"],
            statements: &["TRUNCATE TABLE t, u"],
            expected_statements: &["TRUNCATE \"t\"; TRUNCATE \"u\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a serial table created under test creates its sequence first, in the same statement",
            setup: &[],
            statements: &["CREATE TABLE u (id serial)"],
            expected_statements: &[
                "CREATE SEQUENCE \"u_id_seq\"; CREATE TABLE \"u\" (\"id\" INTEGER NOT NULL DEFAULT nextval('u_id_seq'))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "declared parameter types equal to the columns' go, as DuckDB declares none",
            setup: &["CREATE TABLE t (a integer, b text)"],
            statements: &["PREPARE p (integer, text) AS INSERT INTO t VALUES ($1, $2)"],
            expected_statements: &["PREPARE \"p\" AS INSERT INTO \"t\" VALUES ($1, $2)"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a declared parameter type other than the column's is refused",
            setup: &["CREATE TABLE t (a bigint)"],
            statements: &["PREPARE p (integer) AS INSERT INTO t VALUES ($1)"],
            expected_statements: &[],
            expected_refusal: "a declared parameter type differs",
        },
        EffectTestCase {
            description: "a view replaced with other columns is refused, which PostgreSQL rejects and DuckDB allows",
            setup: &[
                "CREATE TABLE t (a integer, b text)",
                "CREATE VIEW v AS SELECT a FROM t",
            ],
            statements: &["CREATE OR REPLACE VIEW v AS SELECT b FROM t"],
            expected_statements: &[],
            expected_refusal: "changes the view's columns",
        },
        EffectTestCase {
            description: "nextval of a sequence named by a lower-case literal is DuckDB's nextval",
            setup: &["CREATE SEQUENCE s", "CREATE TABLE u (v bigint)"],
            statements: &["INSERT INTO u VALUES (nextval('s'))"],
            expected_statements: &["INSERT INTO \"u\" VALUES (nextval('s'))"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "setval to a literal number, with and without is_called, is DuckDB's setval",
            setup: &["CREATE SEQUENCE s", "CREATE TABLE u (v bigint)"],
            statements: &["INSERT INTO u VALUES (setval('s', 5)), (setval('s', 10, false))"],
            expected_statements: &[
                "INSERT INTO \"u\" VALUES (setval('s', 5)), (setval('s', 10, FALSE))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "setval to 0 is refused, where the sequence's bounds raise an error no kind maps in DuckDB",
            setup: &["CREATE SEQUENCE s", "CREATE TABLE u (v bigint)"],
            statements: &["INSERT INTO u VALUES (setval('s', 0))"],
            expected_statements: &[],
            expected_refusal: "a literal number from 1",
        },
        EffectTestCase {
            description: "lastval after a nextval in VALUES reads that sequence, which setval of another leaves",
            setup: &[
                "CREATE SEQUENCE a",
                "CREATE SEQUENCE b",
                "CREATE TABLE u (v bigint)",
            ],
            statements: &[
                "INSERT INTO u VALUES (nextval('a'))",
                "INSERT INTO u VALUES (setval('b', 40))",
                "INSERT INTO u VALUES (lastval())",
            ],
            expected_statements: &[
                "INSERT INTO \"u\" VALUES (nextval('a'))",
                "INSERT INTO \"u\" VALUES (setval('b', 40))",
                "INSERT INTO \"u\" VALUES (currval('a'))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "lastval after a serial default reads the serial's sequence, and a ROLLBACK keeps it",
            setup: &[
                "CREATE TABLE t (id serial, v integer)",
                "CREATE TABLE u (v bigint)",
            ],
            statements: &[
                "BEGIN",
                "INSERT INTO t (v) VALUES (1), (2)",
                "ROLLBACK",
                "INSERT INTO u VALUES (lastval())",
            ],
            expected_statements: &[
                "BEGIN TRANSACTION",
                "INSERT INTO \"t\" (\"v\") VALUES (1), (2)",
                "ROLLBACK",
                "INSERT INTO \"u\" VALUES (currval('t_id_seq'))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "setval and lastval selected alone return what PostgreSQL returns",
            setup: &["CREATE SEQUENCE s", "CREATE TABLE u (v bigint)"],
            statements: &[
                "SELECT setval('s', 42) AS r",
                "INSERT INTO u VALUES (nextval('s'))",
                "SELECT lastval() AS r",
            ],
            expected_statements: &[
                "SELECT setval('s', 42) AS \"r\"",
                "INSERT INTO \"u\" VALUES (nextval('s'))",
                "SELECT currval('s') AS \"r\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an unaliased call selected alone is named after its function, as PostgreSQL names it",
            setup: &["CREATE SEQUENCE s"],
            statements: &["SELECT setval('s', 42)"],
            expected_statements: &["SELECT setval('s', 42) AS \"setval\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an unaliased call of a qualified function is refused",
            setup: &["CREATE SEQUENCE s"],
            statements: &["SELECT pg_catalog.setval('s', 42)"],
            expected_statements: &[],
            expected_refusal: "no rule names an unaliased result column",
        },
        EffectTestCase {
            description: "lastval after a serial default reads the sequence the column was created with, which a rename of the column keeps",
            setup: &["CREATE TABLE q (id serial, v integer)"],
            statements: &[
                "ALTER TABLE q RENAME COLUMN id TO k",
                "INSERT INTO q (v) VALUES (5)",
                "SELECT lastval() AS r",
            ],
            expected_statements: &[
                "ALTER TABLE \"q\" RENAME COLUMN \"id\" TO \"k\"",
                "INSERT INTO \"q\" (\"v\") VALUES (5)",
                "SELECT currval('q_id_seq') AS \"r\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "lastval after reading a view that calls nextval is refused",
            setup: &[
                "CREATE SEQUENCE s",
                "CREATE SEQUENCE t",
                "CREATE TABLE k (id bigint)",
                "CREATE VIEW v AS SELECT nextval('t') AS n",
            ],
            statements: &[
                "INSERT INTO k VALUES (nextval('s'))",
                "SELECT * FROM v",
                "SELECT lastval() AS r",
            ],
            expected_statements: &[],
            expected_refusal: "does not show",
        },
        EffectTestCase {
            description: "lastval before any nextval is refused",
            setup: &["CREATE SEQUENCE a", "CREATE TABLE u (v bigint)"],
            statements: &["INSERT INTO u VALUES (lastval())"],
            expected_statements: &[],
            expected_refusal: "before any nextval",
        },
        EffectTestCase {
            description: "lastval after a nextval that may run on no row is refused",
            setup: &["CREATE SEQUENCE a", "CREATE TABLE u (v bigint)"],
            statements: &[
                "INSERT INTO u SELECT nextval('a') FROM u",
                "INSERT INTO u VALUES (lastval())",
            ],
            expected_statements: &[],
            expected_refusal: "does not show",
        },
        EffectTestCase {
            description: "lastval in the statement that advances a sequence is refused",
            setup: &["CREATE SEQUENCE a", "CREATE TABLE u (v bigint, w bigint)"],
            statements: &["INSERT INTO u VALUES (nextval('a'), lastval())"],
            expected_statements: &[],
            expected_refusal: "itself advances a sequence",
        },
        EffectTestCase {
            description: "set_config of the zone is a SET and the name PostgreSQL returns, utc folded to UTC",
            setup: &[],
            statements: &[
                "SELECT set_config('timezone', 'utc', false)",
                "SELECT set_config('TimeZone', 'America/New_York', false) AS z",
            ],
            expected_statements: &[
                "SET TimeZone = 'UTC'; SELECT 'UTC' AS \"set_config\"",
                "SET TimeZone = 'America/New_York'; SELECT 'America/New_York' AS \"z\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "current_schema in a script that created a schema is refused, as the search path may name it",
            setup: &["CREATE SCHEMA sc", "CREATE TABLE u (v text)"],
            statements: &["INSERT INTO u VALUES (CAST(current_schema AS text))"],
            expected_statements: &[],
            expected_refusal: "created a schema",
        },
        EffectTestCase {
            description: "current_schema in a script with no schema of its own is public",
            setup: &["CREATE TABLE u (v text)"],
            statements: &["INSERT INTO u VALUES (CAST(current_schema AS text))"],
            expected_statements: &["INSERT INTO \"u\" VALUES (CAST('public' AS VARCHAR))"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "enum functions cast to text fold to the labels the script created, quoted as PostgreSQL's array text quotes them",
            setup: &[
                "CREATE TYPE mood AS ENUM ('sad', 'it''s ok', '', 'Zed')",
                "CREATE TABLE u (v text)",
            ],
            statements: &[
                "INSERT INTO u VALUES (enum_first(NULL::mood)::text), (CAST(enum_last('sad'::mood) AS text))",
                "INSERT INTO u VALUES (enum_range(NULL::mood)::text), (enum_range('it''s ok'::mood, NULL)::text)",
                "INSERT INTO u VALUES (enum_range(NULL, ''::mood)::text), (enum_range('Zed'::mood, 'sad'::mood)::text)",
            ],
            expected_statements: &[
                "INSERT INTO \"u\" VALUES ('sad'), ('Zed')",
                "INSERT INTO \"u\" VALUES ('{sad,\"it''s ok\",\"\",Zed}'), ('{\"it''s ok\",\"\",Zed}')",
                "INSERT INTO \"u\" VALUES ('{sad,\"it''s ok\",\"\"}'), ('{}')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an enum range cast to text[] is the text array of its labels",
            setup: &["CREATE TYPE mood AS ENUM ('sad', 'ok')"],
            statements: &["SELECT enum_range(NULL::mood)::text[] AS r"],
            expected_statements: &[
                "SELECT '{' || array_to_string(list_transform(CAST(['sad', 'ok'] AS VARCHAR[]), lambda v: CASE WHEN v IS NULL THEN 'NULL' WHEN v = '' OR lower(v) = 'null' OR regexp_matches(v, '[{}\",\\\\ \\t\\n\\r\\x0B\\f]') THEN '\"' || regexp_replace(v, '([\"\\\\])', '\\\\\\1', 'g') || '\"' ELSE v END), ',') || '}' AS \"r\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an enum label the type lacks is refused, as PostgreSQL raises",
            setup: &[
                "CREATE TYPE mood AS ENUM ('sad')",
                "CREATE TABLE u (v text)",
            ],
            statements: &["INSERT INTO u VALUES (enum_first('nope'::mood)::text)"],
            expected_statements: &[],
            expected_refusal: "no NULL or label cast",
        },
        EffectTestCase {
            description: "an enum function not cast to text is refused, as its rule folds only the labels' text",
            setup: &[
                "CREATE TYPE mood AS ENUM ('sad')",
                "CREATE TABLE u (v text)",
            ],
            statements: &["INSERT INTO u SELECT 'x' WHERE enum_first(NULL::mood) = 'sad'"],
            expected_statements: &[],
            expected_refusal: "enum_first converts only cast to text",
        },
        EffectTestCase {
            description: "set_config of the search path is refused",
            setup: &[],
            statements: &["SELECT set_config('search_path', 'public', false)"],
            expected_statements: &[],
            expected_refusal: "other than a literal TimeZone",
        },
        EffectTestCase {
            description: "a local set_config is refused, as DuckDB has no SET LOCAL",
            setup: &[],
            statements: &["SELECT set_config('TimeZone', 'UTC', true)"],
            expected_statements: &[],
            expected_refusal: "SET LOCAL",
        },
        EffectTestCase {
            description: "set_config of a NULL zone, which PostgreSQL reads as a reset, is refused",
            setup: &[],
            statements: &["SELECT set_config('TimeZone', NULL, false)"],
            expected_statements: &[],
            expected_refusal: "no literal UTC or region name",
        },
        EffectTestCase {
            description: "set_config nested in a larger query is refused",
            setup: &["CREATE TABLE u (v text)"],
            statements: &["INSERT INTO u SELECT set_config('TimeZone', 'UTC', false)"],
            expected_statements: &[],
            expected_refusal: "converts only as an effect statement",
        },
        EffectTestCase {
            description: "set_config selected with a FROM clause is refused",
            setup: &["CREATE TABLE u (v text)"],
            statements: &["SELECT set_config('TimeZone', 'UTC', false) FROM u"],
            expected_statements: &[],
            expected_refusal: "no rule handles `from` set on select",
        },
        EffectTestCase {
            description: "a zone set inside a transaction is refused, as ROLLBACK undoes it only in PostgreSQL",
            setup: &[],
            statements: &["BEGIN", "SET TimeZone = 'Asia/Tokyo'", "ROLLBACK"],
            expected_statements: &[],
            expected_refusal: "goes back on ROLLBACK",
        },
        EffectTestCase {
            description: "INSERT ... RETURNING of the table's own bigint column converts",
            setup: &["CREATE SEQUENCE a", "CREATE TABLE u (v bigint)"],
            statements: &["INSERT INTO u VALUES (nextval('a')), (nextval('a')) RETURNING v"],
            expected_statements: &[
                "INSERT INTO \"u\" VALUES (nextval('a')), (nextval('a')) RETURNING \"v\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an unaliased lastval() is named lastval, as PostgreSQL names a call by its function",
            setup: &["CREATE SEQUENCE a", "CREATE TABLE u (v bigint)"],
            statements: &[
                "INSERT INTO u VALUES (nextval('a')) RETURNING v",
                "SELECT lastval()",
            ],
            expected_statements: &[
                "INSERT INTO \"u\" VALUES (nextval('a')) RETURNING \"v\"",
                "SELECT currval('a') AS \"lastval\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "INSERT ... RETURNING of an expression is refused",
            setup: &["CREATE TABLE u (v bigint)"],
            statements: &["INSERT INTO u VALUES (1) RETURNING v + 1"],
            expected_statements: &[],
            expected_refusal: "no rule converts RETURNING of anything but",
        },
        EffectTestCase {
            description: "a SELECT reading the case's table converts as a query",
            setup: &["CREATE TABLE u (v integer)"],
            statements: &["SELECT v FROM u"],
            expected_statements: &["SELECT \"v\" AS \"v\" FROM \"u\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "nextval of a mixed-case name is refused, as regclass folds it",
            setup: &["CREATE SEQUENCE s", "CREATE TABLE u (v bigint)"],
            statements: &["INSERT INTO u VALUES (nextval('S'))"],
            expected_statements: &[],
            expected_refusal: "lower-case literal",
        },
        EffectTestCase {
            description: "a length PostgreSQL enforces is refused",
            setup: &["CREATE TABLE t (a varchar(3))"],
            statements: &["INSERT INTO t VALUES ('abc')"],
            expected_statements: &[],
            expected_refusal: "a column length PostgreSQL enforces",
        },
        EffectTestCase {
            description: "a default other than a constant is refused, as it may be volatile",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &["ALTER TABLE t ADD COLUMN b integer DEFAULT abs(-3)"],
            expected_statements: &[],
            expected_refusal: "may be volatile",
        },
        EffectTestCase {
            description: "a narrowing type change is refused",
            setup: &["CREATE TABLE t (a bigint)"],
            statements: &["ALTER TABLE t ALTER COLUMN a TYPE integer"],
            expected_statements: &[],
            expected_refusal: "converts its values",
        },
        EffectTestCase {
            description: "COMMIT outside a transaction only warns in PostgreSQL",
            setup: &[],
            statements: &["COMMIT"],
            expected_statements: &[],
            expected_refusal: "PostgreSQL warns",
        },
        EffectTestCase {
            description: "an offset zone reads with the opposite sign in POSIX rules",
            setup: &[],
            statements: &["SET TimeZone = '+02'"],
            expected_statements: &[],
            expected_refusal: "no zone name",
        },
        EffectTestCase {
            description: "a setting that changes how values are written is refused",
            setup: &[],
            statements: &["SET datestyle = 'German'"],
            expected_statements: &[],
            expected_refusal: "the setting `datestyle`",
        },
        EffectTestCase {
            description: "dropping a serial table is refused: PostgreSQL drops its sequence, DuckDB keeps it",
            setup: &["CREATE TABLE t (id serial, a integer)"],
            statements: &["DROP TABLE t"],
            expected_statements: &[],
            expected_refusal: "sequences a table's serial columns own",
        },
        EffectTestCase {
            description: "dropping a serial column is refused, even after it is renamed",
            setup: &["CREATE TABLE t (id serial, a integer)"],
            statements: &[
                "ALTER TABLE t RENAME COLUMN id TO k",
                "ALTER TABLE t DROP COLUMN k",
            ],
            expected_statements: &[],
            expected_refusal: "sequence a serial column owns",
        },
        EffectTestCase {
            description: "dropping a plain column of a serial table converts",
            setup: &["CREATE TABLE t (id serial, a integer)"],
            statements: &["ALTER TABLE t DROP COLUMN a"],
            expected_statements: &["ALTER TABLE \"t\" DROP COLUMN \"a\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a serial table IF NOT EXISTS is refused, as DuckDB would create its sequence regardless",
            setup: &["CREATE TABLE u (a integer)"],
            statements: &["CREATE TABLE IF NOT EXISTS u (id serial)"],
            expected_statements: &[],
            expected_refusal: "creates a serial column's sequence even where the table exists",
        },
        EffectTestCase {
            description: "a serial table whose name is taken is refused",
            setup: &["CREATE TABLE u (a integer)"],
            statements: &["CREATE TABLE u (id serial)"],
            expected_statements: &[],
            expected_refusal: "creates a serial column's sequence even where the table exists",
        },
        EffectTestCase {
            description: "renaming a table a view may read is refused",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE VIEW v AS SELECT a FROM t",
            ],
            statements: &["ALTER TABLE t RENAME TO u"],
            expected_statements: &[],
            expected_refusal: "follows a rename in PostgreSQL",
        },
        EffectTestCase {
            description: "renaming a column a view may read is refused",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE VIEW v AS SELECT a FROM t",
            ],
            statements: &["ALTER TABLE t RENAME COLUMN a TO b"],
            expected_statements: &[],
            expected_refusal: "follows a rename in PostgreSQL",
        },
        EffectTestCase {
            description: "renaming a table no view reads converts",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &["ALTER TABLE t RENAME TO u"],
            expected_statements: &["ALTER TABLE \"t\" RENAME TO \"u\""],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a serial whose sequence name a table already has is refused",
            setup: &["CREATE TABLE t_id_seq (a integer)"],
            statements: &["CREATE TABLE t (id serial)"],
            expected_statements: &[],
            expected_refusal: "already named `t_id_seq`",
        },
        EffectTestCase {
            description: "a serial whose sequence name a renamed table's serial still owns is refused, as PostgreSQL then names it t_id_seq1",
            setup: &["CREATE TABLE t (id serial)", "ALTER TABLE t RENAME TO t2"],
            statements: &["CREATE TABLE t (id serial)"],
            expected_statements: &[],
            expected_refusal: "already named `t_id_seq`",
        },
        EffectTestCase {
            description: "a serial table repeating a column name is refused, as DuckDB keeps the sequence it created",
            setup: &[],
            statements: &["CREATE TABLE t (id serial, id integer)"],
            expected_statements: &[],
            expected_refusal: "or the definition fails",
        },
        EffectTestCase {
            description: "a serial table with two primary keys is refused",
            setup: &[],
            statements: &["CREATE TABLE t (id serial PRIMARY KEY, b integer PRIMARY KEY)"],
            expected_statements: &[],
            expected_refusal: "or the definition fails",
        },
        EffectTestCase {
            description: "ADD UNIQUE and ADD PRIMARY KEY on columns convert as written",
            setup: &["CREATE TABLE t (a integer, b integer NOT NULL)"],
            statements: &[
                "ALTER TABLE t ADD CONSTRAINT t_u UNIQUE (a)",
                "ALTER TABLE t ADD PRIMARY KEY (b) NOT DEFERRABLE",
                "ALTER TABLE t ALTER COLUMN a SET DEFAULT 1",
            ],
            expected_statements: &[
                "ALTER TABLE \"t\" ADD UNIQUE (\"a\")",
                "ALTER TABLE \"t\" ADD PRIMARY KEY (\"b\")",
                "ALTER TABLE \"t\" ALTER COLUMN \"a\" SET DEFAULT 1",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a constraint taking over a unique index drops the index, adds the constraint and makes the index again under the constraint's name",
            setup: &[
                "CREATE TABLE t (a integer NOT NULL, b text)",
                "CREATE UNIQUE INDEX i ON t (a)",
            ],
            statements: &["ALTER TABLE t ADD CONSTRAINT k PRIMARY KEY USING INDEX i"],
            expected_statements: &[
                "DROP INDEX \"i\"; ALTER TABLE \"t\" ADD PRIMARY KEY (\"a\"); CREATE UNIQUE INDEX \"k\" ON \"t\" (\"a\")",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a primary key taking over an index on a column that may hold NULL is refused, as DuckDB fails after dropping the index, even after a SET NOT NULL PostgreSQL may have rejected",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "ALTER TABLE t ALTER COLUMN a SET NOT NULL",
                "CREATE UNIQUE INDEX i ON t (a)",
                "ALTER TABLE t ADD PRIMARY KEY USING INDEX i",
            ],
            expected_statements: &[],
            expected_refusal: "may hold NULL",
        },
        EffectTestCase {
            description: "ADD CHECK is refused with DuckDB's reason",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &["ALTER TABLE t ADD CHECK (a > 0)"],
            expected_statements: &[],
            expected_refusal: "No support for adding CHECK constraints with ALTER TABLE",
        },
        EffectTestCase {
            description: "ADD FOREIGN KEY is refused with DuckDB's reason",
            setup: &[
                "CREATE TABLE p (a integer PRIMARY KEY)",
                "CREATE TABLE t (a integer)",
            ],
            statements: &["ALTER TABLE t ADD FOREIGN KEY (a) REFERENCES p (a)"],
            expected_statements: &[],
            expected_refusal: "No support for adding FOREIGN_KEY constraints with ALTER TABLE",
        },
        EffectTestCase {
            description: "a second UNIQUE on the same columns is refused, which PostgreSQL adds and DuckDB refuses",
            setup: &["CREATE TABLE t (a integer UNIQUE)"],
            statements: &["ALTER TABLE t ADD UNIQUE (a)"],
            expected_statements: &[],
            expected_refusal: "already holds this constraint",
        },
        EffectTestCase {
            description: "dropping a column a constraint keys is refused, which PostgreSQL drops with it",
            setup: &["CREATE TABLE t (a integer, b integer)"],
            statements: &[
                "ALTER TABLE t ADD UNIQUE (a)",
                "ALTER TABLE t DROP COLUMN a",
            ],
            expected_statements: &[],
            expected_refusal: "drops the UNIQUE or PRIMARY KEY constraint",
        },
        EffectTestCase {
            description: "changing the type of a keyed column is refused, which DuckDB refuses to do",
            setup: &["CREATE TABLE t (a integer PRIMARY KEY)"],
            statements: &["ALTER TABLE t ALTER COLUMN a TYPE bigint"],
            expected_statements: &[],
            expected_refusal: "type of a UNIQUE or PRIMARY KEY column",
        },
        EffectTestCase {
            description: "renaming a table an index depends on is refused, which DuckDB refuses to alter",
            setup: &["CREATE TABLE t (a integer)", "CREATE INDEX i ON t (a)"],
            statements: &["ALTER TABLE t RENAME TO u"],
            expected_statements: &[],
            expected_refusal: "an index depends on the table",
        },
        EffectTestCase {
            description: "dropping the index a constraint owns is refused, which PostgreSQL refuses",
            setup: &[
                "CREATE TABLE t (a integer NOT NULL)",
                "CREATE UNIQUE INDEX i ON t (a)",
            ],
            statements: &["ALTER TABLE t ADD UNIQUE USING INDEX i", "DROP INDEX i"],
            expected_statements: &[],
            expected_refusal: "index a constraint uses",
        },
        EffectTestCase {
            description: "dropping a column while a view exists is refused",
            setup: &[
                "CREATE TABLE t (a integer, b integer)",
                "CREATE VIEW v AS SELECT a FROM t",
            ],
            statements: &["ALTER TABLE t DROP COLUMN a"],
            expected_statements: &[],
            expected_refusal: "refuses to drop and DuckDB drops",
        },
        EffectTestCase {
            description: "a SQL function becomes a typed macro, and a call passes each argument as its parameter's type",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
                "INSERT INTO t VALUES (f(1, '2'))",
            ],
            expected_statements: &[
                "CREATE MACRO \"f\"(\"a\" INTEGER, \"b\" INTEGER) AS (\"a\" + \"b\")",
                "INSERT INTO \"t\" VALUES (\"f\"(1, 2))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "STRICT returns NULL for a NULL argument without evaluating the body; CALLED ON NULL INPUT evaluates it",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "CREATE FUNCTION g(a integer) RETURNS integer STRICT RETURN coalesce(a, 7)",
                "ALTER FUNCTION g(integer) CALLED ON NULL INPUT",
            ],
            expected_statements: &[
                "CREATE MACRO \"g\"(\"a\" INTEGER) AS CASE WHEN \"a\" IS NULL THEN NULL ELSE coalesce(\"a\", 7) END",
                "CREATE OR REPLACE MACRO \"g\"(\"a\" INTEGER) AS coalesce(\"a\", 7)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a body's result is cast to the declared type, as PostgreSQL's assignment does",
            setup: &[],
            statements: &["CREATE FUNCTION w(a integer) RETURNS bigint RETURN a * 2"],
            expected_statements: &[
                "CREATE MACRO \"w\"(\"a\" INTEGER) AS CAST((\"a\" * 2) AS BIGINT)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a constant argument the body never reads, which PostgreSQL folds and raises on when it plans the call, is refused",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "CREATE FUNCTION f(a integer) RETURNS integer RETURN 1",
                "INSERT INTO t VALUES (f(1 / 0))",
            ],
            expected_statements: &[],
            expected_refusal: "the macro may never evaluate the argument for `a`",
        },
        EffectTestCase {
            description: "a constant argument the body reads only in a CASE branch is refused",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "CREATE FUNCTION g(a integer, b integer) RETURNS integer RETURN CASE WHEN a > 0 THEN b END",
                "INSERT INTO t VALUES (g(0, 1 / 0))",
            ],
            expected_statements: &[],
            expected_refusal: "the macro may never evaluate the argument for `b`",
        },
        EffectTestCase {
            description: "a STRICT function's second argument, which its NULL test may skip, is refused when it can raise",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "CREATE FUNCTION g(a integer, b integer) RETURNS integer STRICT RETURN a + b",
                "INSERT INTO t VALUES (g(NULL, 1 / 0))",
            ],
            expected_statements: &[],
            expected_refusal: "the macro may never evaluate the argument for `b`",
        },
        EffectTestCase {
            description: "a NULL argument, which lets DuckDB fold the body's operator without evaluating the other, refuses a raising one",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "CREATE FUNCTION h(a integer, b integer) RETURNS integer RETURN a + b",
                "INSERT INTO t VALUES (h(2147483647 + 1, CAST(NULL AS integer)))",
            ],
            expected_statements: &[],
            expected_refusal: "the macro may never evaluate the argument for `a`",
        },
        EffectTestCase {
            description: "replacing a function a view may call by a body that stops reading a parameter is refused",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "CREATE FUNCTION f(a integer) RETURNS integer RETURN a",
                "CREATE VIEW v AS SELECT f(2147483647 + 1) AS x",
                "CREATE OR REPLACE FUNCTION f(a integer) RETURNS integer RETURN 1",
            ],
            expected_statements: &[],
            expected_refusal: "would leave an argument unevaluated that its body evaluated",
        },
        EffectTestCase {
            description: "a literal for a parameter the body never reads, and a raising argument the body always reads, convert",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "CREATE FUNCTION f(a integer) RETURNS integer RETURN 1",
                "CREATE FUNCTION same(a integer) RETURNS integer RETURN a",
                "INSERT INTO t VALUES (f(5)), (same(2147483647 + 1))",
            ],
            expected_statements: &[
                "CREATE MACRO \"f\"(\"a\" INTEGER) AS 1",
                "CREATE MACRO \"same\"(\"a\" INTEGER) AS \"a\"",
                "INSERT INTO \"t\" VALUES (\"f\"(5)), (\"same\"((2147483647 + 1)))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "CREATE OR REPLACE VIEW of a view a column comment is on, which DuckDB's new view drops, is refused",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE VIEW v AS SELECT a FROM t",
            ],
            statements: &[
                "COMMENT ON COLUMN v.a IS 'q'",
                "CREATE OR REPLACE VIEW v AS SELECT a FROM t",
            ],
            expected_statements: &[],
            expected_refusal: "CREATE OR REPLACE VIEW of a view holding a comment",
        },
        EffectTestCase {
            description: "a comment set after the view is replaced converts",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE VIEW v AS SELECT a FROM t",
            ],
            statements: &[
                "CREATE OR REPLACE VIEW v AS SELECT a FROM t",
                "COMMENT ON VIEW v IS 'q'",
            ],
            expected_statements: &[
                "CREATE OR REPLACE VIEW \"v\" AS SELECT \"a\" AS \"a\" FROM \"t\"",
                "COMMENT ON VIEW \"v\" IS 'q'",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a second function of the same name, which PostgreSQL keeps as an overload, is refused",
            setup: &[
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
            ],
            statements: &["CREATE FUNCTION f(a bigint) RETURNS integer RETURN 1"],
            expected_statements: &[],
            expected_refusal: "already has a function named like `f`",
        },
        EffectTestCase {
            description: "a name differing only in case, which DuckDB's macros fold, is refused",
            setup: &[
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
            ],
            statements: &["CREATE FUNCTION \"F\"(a integer) RETURNS integer RETURN a"],
            expected_statements: &[],
            expected_refusal: "already has a function named like `F`",
        },
        EffectTestCase {
            description: "OR REPLACE with another result, which PostgreSQL refuses and a macro would take, is refused",
            setup: &[
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
            ],
            statements: &[
                "CREATE OR REPLACE FUNCTION f(a integer, b integer) RETURNS bigint RETURN a",
            ],
            expected_statements: &[],
            expected_refusal: "other parameters or another result",
        },
        EffectTestCase {
            description: "a name pg_catalog holds, which every call reaches first, is refused",
            setup: &[],
            statements: &["CREATE FUNCTION abs(a integer) RETURNS integer RETURN a"],
            expected_statements: &[],
            expected_refusal: "names a built-in function",
        },
        EffectTestCase {
            description: "a name only pg_catalog holds, which PostgreSQL resolves before the script's function, is refused",
            setup: &[],
            statements: &["CREATE FUNCTION int4pl(a integer) RETURNS integer RETURN a"],
            expected_statements: &[],
            expected_refusal: "names a built-in function",
        },
        EffectTestCase {
            description: "a name only DuckDB holds, whose built-in the macro would hide, is refused",
            setup: &[],
            statements: &["CREATE FUNCTION list_reverse(a integer) RETURNS integer RETURN a"],
            expected_statements: &[],
            expected_refusal: "names a built-in function",
        },
        EffectTestCase {
            description: "a body calling a volatile function is refused",
            setup: &[],
            statements: &[
                "CREATE FUNCTION v(a double precision) RETURNS double precision RETURN a + random()",
            ],
            expected_statements: &[],
            expected_refusal: "calls `random`",
        },
        EffectTestCase {
            description: "a body reading the clock without parentheses is refused",
            setup: &[],
            statements: &["CREATE FUNCTION v(a date) RETURNS boolean RETURN a = current_date"],
            expected_statements: &[],
            expected_refusal: "calls `current_date`",
        },
        EffectTestCase {
            description: "an argument PostgreSQL passes only by an explicit cast is refused",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
            ],
            statements: &["INSERT INTO t VALUES (f(1::bigint, 2))"],
            expected_statements: &[],
            expected_refusal: "only by a cast",
        },
        EffectTestCase {
            description: "a volatile argument, which a macro may evaluate once per use of its parameter, is refused",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
            ],
            statements: &["INSERT INTO t VALUES (f(nextval('s')::integer, 2))"],
            expected_statements: &[],
            expected_refusal: "calls `nextval`",
        },
        EffectTestCase {
            description: "an OUT parameter is refused",
            setup: &[],
            statements: &["CREATE FUNCTION o(OUT a integer) RETURNS integer RETURN 1"],
            expected_statements: &[],
            expected_refusal: "OUT, INOUT or VARIADIC",
        },
        EffectTestCase {
            description: "another language is refused",
            setup: &[],
            statements: &[
                "CREATE FUNCTION p(a integer) RETURNS integer LANGUAGE plpgsql AS 'begin return a; end'",
            ],
            expected_statements: &[],
            expected_refusal: "language `plpgsql`",
        },
        EffectTestCase {
            description: "a body with a FROM clause is refused",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &["CREATE FUNCTION c() RETURNS integer LANGUAGE sql AS 'SELECT a FROM t'"],
            expected_statements: &[],
            expected_refusal: "one result expression",
        },
        EffectTestCase {
            description: "dropping a function a view could call, which PostgreSQL's view keeps calling, is refused",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
                "CREATE VIEW v AS SELECT f(a, a) AS r FROM t",
            ],
            statements: &["DROP FUNCTION f(integer, integer)"],
            expected_statements: &[],
            expected_refusal: "while a view exists",
        },
        EffectTestCase {
            description: "a rename creates the macro again under the new name, which later calls use",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
            ],
            statements: &[
                "ALTER FUNCTION f(integer, integer) RENAME TO g",
                "INSERT INTO t VALUES (g(1, 2))",
                "DROP ROUTINE g",
            ],
            expected_statements: &[
                "DROP MACRO \"f\"; CREATE MACRO \"g\"(\"a\" INTEGER, \"b\" INTEGER) AS (\"a\" + \"b\")",
                "INSERT INTO \"t\" VALUES (\"g\"(1, 2))",
                "DROP MACRO \"g\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a rename while a view exists keeps the old macro, which DuckDB's view calls by name, beside the new one",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
                "CREATE VIEW v AS SELECT f(a, a) AS r FROM t",
            ],
            statements: &[
                "ALTER FUNCTION f(integer, integer) RENAME TO g",
                "INSERT INTO t VALUES (g(1, 2))",
            ],
            expected_statements: &[
                "CREATE MACRO \"g\"(\"a\" INTEGER, \"b\" INTEGER) AS (\"a\" + \"b\")",
                "INSERT INTO \"t\" VALUES (\"g\"(1, 2))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a function moved to a schema the script creates is called by that schema",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE SCHEMA s",
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
            ],
            statements: &[
                "ALTER FUNCTION f SET SCHEMA s",
                "INSERT INTO t VALUES (s.f(1, 2))",
            ],
            expected_statements: &[
                "DROP MACRO \"f\"; CREATE MACRO \"s\".\"f\"(\"a\" INTEGER, \"b\" INTEGER) AS (\"a\" + \"b\")",
                "INSERT INTO \"t\" VALUES (\"s\".\"f\"(1, 2))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "after a move, the unqualified name no longer reaches the function",
            setup: &[
                "CREATE TABLE t (a integer)",
                "CREATE SCHEMA s",
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
                "ALTER FUNCTION f SET SCHEMA s",
            ],
            statements: &["INSERT INTO t VALUES (f(1, 2))"],
            expected_statements: &[],
            expected_refusal: "no rule converts f",
        },
        EffectTestCase {
            description: "a move to a schema the script does not create is refused",
            setup: &[
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
            ],
            statements: &["ALTER FUNCTION f SET SCHEMA other"],
            expected_statements: &[],
            expected_refusal: "doesn't create schema `other`",
        },
        EffectTestCase {
            description: "a function created in a rolled-back transaction is gone",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "BEGIN",
                "CREATE FUNCTION f(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b'",
                "ROLLBACK",
                "INSERT INTO t VALUES (f(1, 2))",
            ],
            expected_statements: &[],
            expected_refusal: "no rule converts f",
        },
        EffectTestCase {
            description: "a function the script does not define is not dropped",
            setup: &[],
            statements: &["DROP FUNCTION g(integer)"],
            expected_statements: &[],
            expected_refusal: "doesn't define function `g`",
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
        let converted = analyze_effect((&setup, &statements), &[]);
        let converted_statements: Vec<String> = converted
            .as_ref()
            .map_or_else(|_| Vec::new(), |converted| converted.statements.clone());
        let reason: String = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        let expected_statements: Vec<String> = test_case
            .expected_statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        assert_eq!(
            (
                converted_statements,
                reason.contains(test_case.expected_refusal),
                reason.is_empty()
            ),
            (
                expected_statements,
                true,
                test_case.expected_refusal.is_empty()
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_a_statement_refused_as_a_whole_when_converted_then_its_refusal_names_that_statements_own_key()
 {
    const VIEWED: &[&str] = &[
        "CREATE SCHEMA sc",
        "CREATE TABLE t (n integer)",
        "CREATE FUNCTION f(a integer) RETURNS integer RETURN a + 1",
        "CREATE VIEW v AS SELECT f(n) AS m FROM t",
    ];
    let test_cases = [
        EffectRefusalTestCase {
            description: "SET NAMES, which the tree reads as SET client_encoding, names the SET key coverage pairs with the statement's words",
            setup: &[],
            statements: &["SET NAMES 'LATIN1'"],
            expected_construct: "syntax:set_statement",
        },
        EffectRefusalTestCase {
            description: "RESET ALL inside a transaction names its own key, not the SET key",
            setup: &[],
            statements: &["BEGIN", "RESET ALL"],
            expected_construct: "syntax:stmt_reset_all",
        },
        EffectRefusalTestCase {
            description: "DISCARD ALL inside a transaction names DISCARD",
            setup: &[],
            statements: &["BEGIN", "DISCARD ALL"],
            expected_construct: "syntax:stmt_discard",
        },
        EffectRefusalTestCase {
            description: "a SAVEPOINT refused for a later ROLLBACK TO names the rollback, its cause",
            setup: &[],
            statements: &["BEGIN", "SAVEPOINT a", "ROLLBACK TO SAVEPOINT a", "COMMIT"],
            expected_construct: "syntax:stmt_rollback_to_savepoint",
        },
        EffectRefusalTestCase {
            description: "RELEASE of a savepoint never set names RELEASE, not SAVEPOINT",
            setup: &[],
            statements: &["BEGIN", "RELEASE a"],
            expected_construct: "syntax:stmt_release_savepoint",
        },
        EffectRefusalTestCase {
            description: "CREATE DOMAIN with a CHECK constraint names CREATE DOMAIN, not the table, insert or comparison beside it",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "CREATE DOMAIN pos AS integer CHECK (VALUE > 0)",
                "INSERT INTO t VALUES (1)",
            ],
            expected_construct: "syntax:stmt_create_domain",
        },
        EffectRefusalTestCase {
            description: "DROP DOMAIN of a domain a column uses names DROP DOMAIN",
            setup: &[],
            statements: &[
                "CREATE DOMAIN d AS integer",
                "CREATE TABLE u (a d)",
                "DROP DOMAIN d",
            ],
            expected_construct: "syntax:stmt_drop_domain",
        },
        EffectRefusalTestCase {
            description: "CREATE COLLATION FROM a locale that sorts other than by bytes names CREATE COLLATION FROM",
            setup: &[],
            statements: &["CREATE COLLATION c1 FROM \"en_US\""],
            expected_construct: "syntax:stmt_create_collation_from",
        },
        EffectRefusalTestCase {
            description: "CREATE COLLATION of a locale property names its node, as it is no FROM form",
            setup: &[],
            statements: &["CREATE COLLATION c1 (locale = 'en_US')"],
            expected_construct: "node:create_object",
        },
        EffectRefusalTestCase {
            description: "DROP COLLATION of one the script did not create names DROP COLLATION",
            setup: &[],
            statements: &["DROP COLLATION c9"],
            expected_construct: "syntax:stmt_drop_collation",
        },
        EffectRefusalTestCase {
            description: "a cursor declared WITH HOLD names DECLARE, not the BEGIN and COMMIT around it",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &[
                "BEGIN",
                "DECLARE c CURSOR WITH HOLD FOR SELECT a FROM t ORDER BY a",
                "COMMIT",
            ],
            expected_construct: "syntax:stmt_declare",
        },
        EffectRefusalTestCase {
            description: "a cursor declared outside a transaction block names DECLARE",
            setup: &["CREATE TABLE t (a integer)"],
            statements: &["DECLARE c CURSOR FOR SELECT a FROM t ORDER BY a"],
            expected_construct: "syntax:stmt_declare",
        },
        EffectRefusalTestCase {
            description: "DROP FUNCTION while a view exists names DROP FUNCTION",
            setup: VIEWED,
            statements: &["DROP FUNCTION f(integer)"],
            expected_construct: "syntax:stmt_drop_function",
        },
        EffectRefusalTestCase {
            description: "a NOT MATCHED INSERT reading a target column by its bare name, which PostgreSQL rejects too, names the MERGE, not the column",
            setup: &[
                "CREATE TABLE t (a integer, b text, c integer)",
                "CREATE TABLE s (a integer, b text)",
            ],
            statements: &[
                "MERGE INTO t AS d USING s ON d.a = s.a WHEN NOT MATCHED THEN INSERT (a) VALUES (c)",
            ],
            expected_construct: "node:merge",
        },
        EffectRefusalTestCase {
            description: "a MATCHED UPDATE of a column the target lacks keeps naming the column",
            setup: &[
                "CREATE TABLE t (a integer, b text)",
                "CREATE TABLE s (a integer, b text)",
            ],
            statements: &["MERGE INTO t USING s ON t.a = s.a WHEN MATCHED THEN UPDATE SET c = s.b"],
            expected_construct: "node:column",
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
        let construct = analyze_effect((&setup, &statements), &[])
            .err()
            .and_then(|refusal| refusal.construct)
            .map(|construct| construct.key());
        assert_eq!(
            construct.as_deref(),
            Some(test_case.expected_construct),
            "{}",
            test_case.description
        );
    }
}

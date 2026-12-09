//! Effect cases loaded with their scope checked by each warehouse's parser.

use crate::cases::tests::helpers::observed_problem_in;
use crate::cases::tests::test_types::{DialectLoadTestCase, LoadTestCase};

#[test]
fn given_an_effect_case_when_loading_then_its_shape_and_its_postgresql_scope_are_checked() {
    let test_cases = [
        LoadTestCase {
            description: "an effect case with statements and a probe loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "an effect case has no query",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "an effect case has no `expression`, `query`, `canonical` or functions",
            ),
        },
        LoadTestCase {
            description: "an effect case is tagged",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = []\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("an effect case is tagged `effect`"),
        },
        LoadTestCase {
            description: "an effect statement is one statement",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1); DROP TABLE t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("must be one statement, without `;`"),
        },
        LoadTestCase {
            description: "a constraints probe names the constraints it reads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ catalogue = \"constraints\", table = \"t\" }]",
            expected_problem: Some("needs its table and the names it reads"),
        },
        LoadTestCase {
            description: "a session probe reads no table",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET TimeZone = 'UTC'\"]\nstate = [{ catalogue = \"session\", table = \"t\", names = [\"timezone\"] }]",
            expected_problem: Some("needs no table and the names it reads"),
        },
        LoadTestCase {
            description: "a schema the case creates may qualify its names",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\", \"CREATE TABLE sc.t (a integer)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO sc.t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a schema the case does not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO other.t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema `other`, which the case does not create"),
        },
        LoadTestCase {
            description: "another database is outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO db.sc.t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names an object of another database"),
        },
        LoadTestCase {
            description: "CREATE DATABASE is no statement an effect case runs",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE DATABASE d\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is create_database"),
        },
        LoadTestCase {
            description: "a role is no object an effect case creates",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE ROLE r\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is create_object ROLE"),
        },
        LoadTestCase {
            description: "COPY is no statement an effect case runs",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"COPY t FROM '/etc/passwd'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is copy"),
        },
        LoadTestCase {
            description: "SET ROLE is no setting an effect case sets",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET ROLE x\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is utility_statement SET"),
        },
        LoadTestCase {
            description: "SET SESSION AUTHORIZATION is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET SESSION AUTHORIZATION x\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is utility_statement SET"),
        },
        LoadTestCase {
            description: "RESET ALL in the setup is refused, as it resets the recorder's settings",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"RESET ALL\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("discards all session state"),
        },
        LoadTestCase {
            description: "a named setting may be set",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET TimeZone = 'UTC'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a comment on a column of a table in a schema the case creates is read by a comments probe of that table",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\", \"CREATE TABLE sc.t (a integer)\"]\n\n[case.effect]\nstatements = [\"COMMENT ON COLUMN sc.t.a IS 'x'\"]\nstate = [{ catalogue = \"comments\", table = \"sc.t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a comments probe reads one table",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\", \"CREATE TABLE sc.t (a integer)\"]\n\n[case.effect]\nstatements = [\"COMMENT ON TABLE sc.t IS 'x'\"]\nstate = [{ catalogue = \"comments\" }]",
            expected_problem: Some("needs its table and no names"),
        },
        LoadTestCase {
            description: "a comments probe names no objects besides its table",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\", \"CREATE TABLE sc.t (a integer)\"]\n\n[case.effect]\nstatements = [\"COMMENT ON TABLE sc.t IS 'x'\"]\nstate = [{ catalogue = \"comments\", table = \"sc.t\", names = [\"a\"] }]",
            expected_problem: Some("needs its table and no names"),
        },
        LoadTestCase {
            description: "a comment on a relation in a schema the case does not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\", \"CREATE TABLE sc.t (a integer)\"]\n\n[case.effect]\nstatements = [\"COMMENT ON COLUMN other.t.a IS 'x'\"]\nstate = [{ table = \"sc.t\" }]",
            expected_problem: Some("names schema `other`, which the case does not create"),
        },
        LoadTestCase {
            description: "a comment on a table of the system catalogue is outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\", \"CREATE TABLE sc.t (a integer)\"]\n\n[case.effect]\nstatements = [\"COMMENT ON TABLE pg_class IS 'x'\"]\nstate = [{ table = \"sc.t\" }]",
            expected_problem: Some("names a table of the system catalogue"),
        },
        LoadTestCase {
            description: "a comment on a relation of another database is outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\", \"CREATE TABLE sc.t (a integer)\"]\n\n[case.effect]\nstatements = [\"COMMENT ON TABLE db.sc.t IS 'x'\"]\nstate = [{ table = \"sc.t\" }]",
            expected_problem: Some("names an object of another database"),
        },
        LoadTestCase {
            description: "a comment on an object other than a table, view or column is no statement an effect case runs",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\", \"CREATE TABLE sc.t (a integer)\"]\n\n[case.effect]\nstatements = [\"COMMENT ON SCHEMA sc IS 'x'\"]\nstate = [{ table = \"sc.t\" }]",
            expected_problem: Some("is comment SCHEMA, which an effect case may not run"),
        },
        LoadTestCase {
            description: "a function that runs SQL text is no function an effect case may call",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT ts_stat('SELECT 1')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `ts_stat`, which no effect case may call"),
        },
        LoadTestCase {
            description: "an aggregate call, here with DISTINCT, is checked against the allow-list too",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT query_to_xml(DISTINCT 'SELECT 1', true, true, '')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `query_to_xml`, which no effect case may call"),
        },
        LoadTestCase {
            description: "a sequence named in a string is checked like any name",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (nextval('public.orders_id_seq'))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `nextval` on a sequence that names schema `public`"),
        },
        LoadTestCase {
            description: "a sequence of the case's own, unqualified, may be drawn from",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (nextval('s'))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "CREATE SCHEMA IF NOT EXISTS public creates no schema of the case's",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA IF NOT EXISTS public\"]\n\n[case.effect]\nstatements = [\"DELETE FROM public.accounts\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema `public`, which the case does not create"),
        },
        LoadTestCase {
            description: "dropping a schema the case did not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"DROP SCHEMA public CASCADE\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("drops schema `public`, which the case does not create"),
        },
        LoadTestCase {
            description: "dropping a schema the case created is inside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\"]\n\n[case.effect]\nstatements = [\"DROP SCHEMA sc CASCADE\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a probe of a system catalogue table is outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"pg_authid\" }]",
            expected_problem: Some(
                "the probe of `pg_authid` names a table of the system catalogue",
            ),
        },
        LoadTestCase {
            description: "an administration function is no function an effect case may call",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT pg_terminate_backend(1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `pg_terminate_backend`"),
        },
        LoadTestCase {
            description: "setseed and random may be called, since they touch only the session's own generator",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT setseed(0.5) IS NULL\", \"INSERT INTO t SELECT random()\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a function that changes the session's settings is still no function an effect case may call",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT set_config('search_path', 'x', false)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `set_config`, which no effect case may call"),
        },
        LoadTestCase {
            description: "a large-object function is no function an effect case may call",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT lo_import('/etc/passwd')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `lo_import`"),
        },
        LoadTestCase {
            description: "a table of the system catalogue is outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"DELETE FROM pg_class\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names a table of the system catalogue"),
        },
        LoadTestCase {
            description: "ALTER ... OWNER TO is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t OWNER TO r\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("uses OWNER TO"),
        },
        LoadTestCase {
            description: "SET NAMES of any encoding changes only the case's own session",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET NAMES 'LATIN1'\", \"SET client_encoding TO 'UTF8'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a path of schemas the case creates and public stays inside it, read by a probe that names nothing through it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\"]\n\n[case.effect]\nstatements = [\"SET search_path TO sc, public\", \"SET SCHEMA 'sc'\"]\nstate = [{ catalogue = \"tables\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a table probe after the path moves is refused, as the recorder's probe would read the moved path",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\"]\n\n[case.effect]\nstatements = [\"SET search_path TO sc, public\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("reads names through the search path the case moves"),
        },
        LoadTestCase {
            description: "a type the case creates may move to a schema the case creates",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\", \"CREATE TYPE mood AS ENUM ('a')\"]\n\n[case.effect]\nstatements = [\"ALTER TYPE mood RENAME TO feeling\", \"ALTER TYPE feeling SET SCHEMA sc\"]\nstate = [{ catalogue = \"types\", names = [\"mood\", \"feeling\"] }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "moving a table the case creates to a schema it does not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t SET SCHEMA other\"]\nstate = [{ catalogue = \"tables\" }]",
            expected_problem: Some("uses SET SCHEMA, which reaches outside the case"),
        },
        LoadTestCase {
            description: "moving an object the case does not create is outside it, even to a schema the case creates",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\", \"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"ALTER VIEW t SET SCHEMA sc\", \"ALTER TYPE mood SET SCHEMA sc\"]\nstate = [{ catalogue = \"tables\" }]",
            expected_problem: Some(
                "`ALTER VIEW t SET SCHEMA sc` uses SET SCHEMA, which reaches outside the case",
            ),
        },
        LoadTestCase {
            description: "a comments probe after SET SCHEMA is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\"]\n\n[case.effect]\nstatements = [\"SET SCHEMA 'sc'\"]\nstate = [{ catalogue = \"comments\", table = \"t\" }]",
            expected_problem: Some("reads names through the search path the case moves"),
        },
        LoadTestCase {
            description: "a client encoding other than UTF-8 with text beyond ASCII is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET NAMES 'LATIN1'\", \"INSERT INTO t VALUES ('é')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "sets a client encoding other than UTF-8 and may write text beyond ASCII",
            ),
        },
        LoadTestCase {
            description: "an escape string under another client encoding is refused, as its escapes write any character",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET NAMES 'LATIN1'\", \"INSERT INTO t VALUES (E'\\\\u00e9')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "sets a client encoding other than UTF-8 and may write text beyond ASCII",
            ),
        },
        LoadTestCase {
            description: "a Unicode escape string under another client encoding is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET NAMES 'LATIN1'\", \"INSERT INTO t VALUES (U&'\\\\00E9')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "sets a client encoding other than UTF-8 and may write text beyond ASCII",
            ),
        },
        LoadTestCase {
            description: "a function call under another client encoding is refused, as chr and others write any character",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET NAMES 'LATIN1'\", \"INSERT INTO t VALUES (chr(233))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "sets a client encoding other than UTF-8 and may write text beyond ASCII",
            ),
        },
        LoadTestCase {
            description: "a UTF-8 client encoding with text beyond ASCII loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET client_encoding TO 'UTF-8'\", \"INSERT INTO t VALUES ('é')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a bare SET NAMES, which sets no value, is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET NAMES\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is utility_statement SET, which an effect case may not run"),
        },
        LoadTestCase {
            description: "a path naming pg_catalog is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET search_path TO pg_catalog, public\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is utility_statement SET, which an effect case may not run"),
        },
        LoadTestCase {
            description: "a path naming pg_temp is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET search_path TO public, pg_temp\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is utility_statement SET, which an effect case may not run"),
        },
        LoadTestCase {
            description: "a path naming the login user's own schema is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET search_path TO \\\"$user\\\", public\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is utility_statement SET, which an effect case may not run"),
        },
        LoadTestCase {
            description: "a path naming a schema the case does not create is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET search_path TO other\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is utility_statement SET, which an effect case may not run"),
        },
        LoadTestCase {
            description: "RESET of the path is refused, as the server's default names $user",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"RESET search_path\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is utility_statement SET, which an effect case may not run"),
        },
        LoadTestCase {
            description: "set_config of the path to a schema the case creates is still a call no effect case may make",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA sc\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT length(set_config('search_path', 'sc', false))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `set_config`, which no effect case may call"),
        },
        LoadTestCase {
            description: "set_config of the time zone, whose rows the case compares, loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT set_config('TimeZone', 'utc', false)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "set_config of the path is still a call no effect case may make",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT set_config('search_path', 'public', false)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `set_config`, which no effect case may call"),
        },
        LoadTestCase {
            description: "set_config of another session setting is still a call no effect case may make",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT set_config('datestyle', 'ISO', false)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `set_config`, which no effect case may call"),
        },
        LoadTestCase {
            description: "a case cannot claim a statement returns no result set: only the recorded receipt says so",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT pg_typeof(1) AS r\"]\nreturning = true\nno_result_set = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("unknown field `no_result_set`"),
        },
        LoadTestCase {
            description: "pg_typeof, which names its argument's type, loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT pg_typeof(1) AS r\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "enum_first over an enum type the case creates loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TYPE mood AS ENUM ('sad', 'ok')\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT length(enum_first(NULL::mood)::text)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "enum_last over an enum type the case creates loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TYPE mood AS ENUM ('sad', 'ok')\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT length(enum_last(NULL::mood)::text)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "enum_range over an enum type the case creates loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TYPE mood AS ENUM ('sad', 'ok')\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT length(enum_range(NULL::mood)::text)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "current_setting of the time zone, which reads only the session's zone, loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT current_setting('TimeZone') AS z\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "current_setting of the path is still a call no effect case may make",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT current_setting('search_path') AS z\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `current_setting`, which no effect case may call"),
        },
        LoadTestCase {
            description: "current_setting of a setting no literal names is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT current_setting(lower('TimeZone')) AS z\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `current_setting`, which no effect case may call"),
        },
        LoadTestCase {
            description: "current_setting of the time zone in a cast literal is refused by its text",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT current_setting('TimeZone'::text) AS z\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `current_setting`, which no effect case may call"),
        },
        LoadTestCase {
            description: "extract of a field of a value, which reads only its argument, loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT extract(year FROM CAST('2024-05-01' AS date))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "current_time inside pg_typeof, whose type a clock does not change, loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"SET TimeZone = 'Asia/Kolkata'\"]\n\n[case.effect]\nstatements = [\"SELECT pg_typeof(current_time) AS t\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "localtime equal to current_time cast to time, the same instant in one statement, loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"SET TimeZone = 'Asia/Kolkata'\"]\n\n[case.effect]\nstatements = [\"SELECT CAST(current_time(0) AS time) = localtime(0) AS same\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "current_time's offset read by extract of a zone field loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"SET TimeZone = 'Asia/Kolkata'\"]\n\n[case.effect]\nstatements = [\"SELECT extract(TIMEZONE FROM current_time) AS z, extract(timezone_hour FROM current_time) AS h\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "current_time returned raw is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"SET TimeZone = 'Asia/Kolkata'\"]\n\n[case.effect]\nstatements = [\"SELECT current_time AS r\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("reads `current_time` where its value"),
        },
        LoadTestCase {
            description: "localtime cast to text is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"SET TimeZone = 'Asia/Kolkata'\"]\n\n[case.effect]\nstatements = [\"SELECT CAST(localtime AS text) AS r\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("reads `localtime` where its value"),
        },
        LoadTestCase {
            description: "current_time's text cut to its end still shows its fraction and is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"SET TimeZone = 'Asia/Kolkata'\"]\n\n[case.effect]\nstatements = [\"SELECT right(CAST(current_time AS text), 8) AS r\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("reads `current_time` where its value"),
        },
        LoadTestCase {
            description: "extract of a time field of current_time is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"SET TimeZone = 'Asia/Kolkata'\"]\n\n[case.effect]\nstatements = [\"SELECT extract(hour FROM current_time) AS r\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("reads `current_time` where its value"),
        },
        LoadTestCase {
            description: "an equality of localtime with a literal is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"SET TimeZone = 'Asia/Kolkata'\"]\n\n[case.effect]\nstatements = [\"SELECT localtime = CAST('12:00' AS time) AS r\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("reads `localtime` where its value"),
        },
        LoadTestCase {
            description: "localtime inserted into a table the state compares is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT length(CAST(localtime AS text))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("reads `localtime` where its value"),
        },
        LoadTestCase {
            description: "set_config of a setting no literal names is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT set_config(lower('TimeZone'), 'UTC', false)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `set_config`, which no effect case may call"),
        },
        LoadTestCase {
            description: "set_config of a concatenated name is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT set_config('time' || 'zone', 'UTC', false)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `set_config`, which no effect case may call"),
        },
        LoadTestCase {
            description: "set_config of a name with a leading space is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT set_config(' timezone', 'UTC', false)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `set_config`, which no effect case may call"),
        },
        LoadTestCase {
            description: "set_config of an escape string, which the parser folds to the plain name, is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT set_config(E'time\\\\x7aone', 'UTC', false)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `set_config`, which no effect case may call"),
        },
        LoadTestCase {
            description: "set_config of a dollar-quoted name, which the parser folds to the plain name, is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT set_config($$timezone$$, 'UTC', false)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `set_config`, which no effect case may call"),
        },
        LoadTestCase {
            description: "set_config of a name cast to text is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT set_config('timezone'::text, 'UTC', false)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `set_config`, which no effect case may call"),
        },
        LoadTestCase {
            description: "set_config of a parameter is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT set_config($1, 'UTC', false)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `set_config`, which no effect case may call"),
        },
        LoadTestCase {
            description: "setval of a sequence no literal names is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT setval(lower('s'), 5)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `setval` on a sequence no string literal names"),
        },
        LoadTestCase {
            description: "setval and lastval of a sequence the case creates load",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SEQUENCE s\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT setval('s', 5)\", \"INSERT INTO t SELECT lastval()\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a SELECT whose rows the case does not compare is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SELECT 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is select , which an effect case may not run"),
        },
        LoadTestCase {
            description: "DISCARD PLANS, TEMP and SEQUENCES reset only the case's own session",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"DISCARD PLANS\", \"DISCARD TEMP\", \"DISCARD SEQUENCES\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "DISCARD ALL as the last statement loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\", \"DISCARD ALL\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "DISCARD ALL before another statement is refused, as it resets the recorder's settings",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"DISCARD ALL\", \"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("discards all session state"),
        },
        LoadTestCase {
            description: "DISCARD ALL in the setup is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"DISCARD ALL\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("discards all session state"),
        },
        LoadTestCase {
            description: "DISCARD ALL in a function body is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f() RETURNS void LANGUAGE sql AS 'DISCARD ALL'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("has a function body statement that discards all session state"),
        },
        LoadTestCase {
            description: "RESET ALL as the last statement loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\", \"RESET ALL\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "RESET ALL before another statement is refused, as it resets the recorder's settings",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"RESET ALL\", \"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("discards all session state"),
        },
        LoadTestCase {
            description: "SET TRANSACTION and SET SESSION CHARACTERISTICS of the transaction modes load",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL SERIALIZABLE, READ ONLY, DEFERRABLE\", \"BEGIN\", \"SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ WRITE, NOT DEFERRABLE\", \"COMMIT\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "SET TRANSACTION SNAPSHOT, which reads another session's snapshot, is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN\", \"SET TRANSACTION SNAPSHOT '00000003-0000001B-1'\", \"COMMIT\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is utility_statement SET"),
        },
        LoadTestCase {
            description: "a transaction mode set as a plain setting beyond the listed modes is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET default_transaction_read_only = on\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is utility_statement SET"),
        },
        LoadTestCase {
            description: "a transaction mode set for the database, outside the case's own session, is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ALTER DATABASE current SET default_transaction_read_only = on\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("which an effect case may not run"),
        },
        LoadTestCase {
            description: "a domain the case creates may be altered, used and dropped",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE DOMAIN d AS integer CHECK (VALUE > 0)\", \"ALTER DOMAIN d ADD CONSTRAINT d_max CHECK (VALUE < 100)\", \"CREATE TABLE u (a d)\", \"DROP TABLE u\", \"DROP DOMAIN d\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a collation the case creates, from a locale or a built-in one, may be renamed and dropped",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE COLLATION c1 (provider = libc, locale = 'C')\", \"CREATE COLLATION c2 FROM \\\"C\\\"\", \"ALTER COLLATION c1 RENAME TO c3\", \"DROP COLLATION c3, c2\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a materialized view the case creates may be refreshed, renamed and dropped",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE MATERIALIZED VIEW mv AS SELECT a FROM t\", \"INSERT INTO t VALUES (1)\", \"REFRESH MATERIALIZED VIEW mv\", \"ALTER MATERIALIZED VIEW mv RENAME TO mv2\", \"DROP MATERIALIZED VIEW mv2\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "cursors, which live only in the case's own session, may be declared, fetched, moved and closed",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN\", \"DECLARE c CURSOR FOR SELECT a FROM t\", \"FETCH 2 FROM c\", \"MOVE NEXT IN c\", \"CLOSE c\", \"DECLARE h CURSOR WITH HOLD FOR SELECT a FROM t\", \"COMMIT\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a domain created in the setup in a schema the case does not create is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE DOMAIN other.d AS integer\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "`CREATE DOMAIN other.d AS integer` names schema `other`, which the case does not create",
            ),
        },
        LoadTestCase {
            description: "dropping a domain of a schema the case does not create is refused, though DROP DOMAIN writes its name as a type",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"DROP DOMAIN other.d\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names type `other.d` outside the schemas the case creates"),
        },
        LoadTestCase {
            description: "dropping a type of pg_catalog is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"DROP TYPE pg_catalog.mood\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "names type `pg_catalog.mood` outside the schemas the case creates",
            ),
        },
        LoadTestCase {
            description: "altering a collation of pg_catalog is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ALTER COLLATION pg_catalog.\\\"C\\\" RENAME TO c9\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema `pg_catalog`, which the case does not create"),
        },
        LoadTestCase {
            description: "refreshing a materialized view of another database is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"REFRESH MATERIALIZED VIEW db.s.mv\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names an object of another database"),
        },
        LoadTestCase {
            description: "a cursor over the system catalogue is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN\", \"DECLARE c CURSOR FOR SELECT relname FROM pg_class\", \"COMMIT\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names a table of the system catalogue"),
        },
        LoadTestCase {
            description: "moving a materialized view to another tablespace is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE MATERIALIZED VIEW mv AS SELECT 1\", \"ALTER MATERIALIZED VIEW mv SET TABLESPACE ts\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("uses SET TABLESPACE, which reaches outside the case"),
        },
        LoadTestCase {
            description: "a utility still off the list, LISTEN, is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"LISTEN ch\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("which an effect case may not run"),
        },
        LoadTestCase {
            description: "an object kind still off the list, a conversion, is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE CONVERSION cv FOR 'LATIN1' TO 'UTF8' FROM iso8859_1_to_utf8\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("which an effect case may not run"),
        },
        LoadTestCase {
            description: "the setup is checked too",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE EXTENSION hstore\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is create_object EXTENSION"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            observed_problem_in(
                "postgres",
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

#[test]
fn given_a_sql_function_in_an_effect_case_when_loading_then_only_the_case_s_own_functions_are_inside_it()
 {
    let test_cases = [
        LoadTestCase {
            description: "a SQL function the case creates may be called",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a + 1'\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (f(1))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a RETURN body, STRICT and a volatility stay inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer IMMUTABLE STRICT RETURN a * 2\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (f(1))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a function in another language runs code the check cannot read",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE plpgsql AS 'begin return a; end'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("whose body this check cannot read"),
        },
        LoadTestCase {
            description: "a function running as its owner is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql SECURITY DEFINER AS 'SELECT a'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates a function with `SECURITY DEFINER`"),
        },
        LoadTestCase {
            description: "a function setting a setting while it runs is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql SET search_path = public AS 'SELECT a'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates a function with `SET`"),
        },
        LoadTestCase {
            description: "a string body calling a function off the allow-list is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a text) RETURNS text LANGUAGE sql AS 'SELECT pg_read_file(a)'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("has a function body statement that calls `pg_read_file`"),
        },
        LoadTestCase {
            description: "a function named like one pg_catalog holds is refused, since a call reaches the built-in first",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION pg_read_file(a text) RETURNS text LANGUAGE sql AS 'SELECT a'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates `pg_read_file`, which pg_catalog holds"),
        },
        LoadTestCase {
            description: "a function the case does not create is still no function an effect case may call",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a + 1'\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (g(1))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `g`, which no effect case may call"),
        },
        LoadTestCase {
            description: "a qualified function outside the case's schemas is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a + 1'\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (other.f(1))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `other.f`, which is no function the case creates"),
        },
        LoadTestCase {
            description: "dropping a function the case created is inside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a + 1'\"]\n\n[case.effect]\nstatements = [\"DROP FUNCTION f(integer)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "dropping a function the case did not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a + 1'\"]\n\n[case.effect]\nstatements = [\"DROP FUNCTION abs(integer)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names function `abs`, which the case does not create"),
        },
        LoadTestCase {
            description: "dropping a routine the case did not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"DROP ROUTINE g\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names function `g`, which the case does not create"),
        },
        LoadTestCase {
            description: "a function renamed by the case may be called by its new name",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a + 1'\"]\n\n[case.effect]\nstatements = [\"ALTER FUNCTION f(integer) RENAME TO g\", \"INSERT INTO t VALUES (g(1))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a function moved to a schema the case creates may be called there",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE SCHEMA sc\", \"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a + 1'\"]\n\n[case.effect]\nstatements = [\"ALTER ROUTINE f SET SCHEMA sc\", \"INSERT INTO t VALUES (sc.f(1))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "moving a function to a schema the case does not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a + 1'\"]\n\n[case.effect]\nstatements = [\"ALTER FUNCTION f SET SCHEMA other\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "moves a function to schema `other`, which the case does not create",
            ),
        },
        LoadTestCase {
            description: "a function's NULL-input behaviour may change",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a + 1'\"]\n\n[case.effect]\nstatements = [\"ALTER FUNCTION f STRICT\", \"ALTER FUNCTION f CALLED ON NULL INPUT\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a function's settings may not change",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a + 1'\"]\n\n[case.effect]\nstatements = [\"ALTER FUNCTION f SET search_path = public\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("alters a function's `SET`"),
        },
        LoadTestCase {
            description: "a function's owner may not change",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a + 1'\"]\n\n[case.effect]\nstatements = [\"ALTER FUNCTION f OWNER TO u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("alters a function with OWNER TO"),
        },
        LoadTestCase {
            description: "altering a function the case did not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"ALTER FUNCTION lower(text) RENAME TO l\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names function `lower`, which the case does not create"),
        },
        LoadTestCase {
            description: "a BEGIN ATOMIC function in the setup may hold `;` and be called",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\", \"CREATE FUNCTION f(a integer) RETURNS integer BEGIN ATOMIC SELECT a + 1; END\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (f(1))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a BEGIN ATOMIC function under test may hold `;`",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a integer) RETURNS integer BEGIN ATOMIC SELECT a + 1; END\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a BEGIN ATOMIC body running a statement the case may not run is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a integer) RETURNS integer BEGIN ATOMIC CREATE ROLE r; END\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("has a function body statement that is create_object ROLE"),
        },
        LoadTestCase {
            description: "every statement of a BEGIN ATOMIC body is checked, not only the first",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a integer) RETURNS integer BEGIN ATOMIC SELECT a + 1; SELECT a + 2; COPY t FROM '/etc/passwd'; END\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("has a function body statement that is copy"),
        },
        LoadTestCase {
            description: "a statement after a BEGIN ATOMIC function's END makes two statements, which `;` may not join",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a integer) RETURNS integer BEGIN ATOMIC SELECT a + 1; END; DROP TABLE t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("must be one statement, without `;`"),
        },
        LoadTestCase {
            description: "the constructor of a range type the case creates may be called",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a text)\"]\n\n[case.effect]\nstatements = [\"CREATE TYPE floatrange AS RANGE (subtype = float8)\", \"INSERT INTO t VALUES (floatrange(1, 2)::text)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a range type gives no constructor under another name",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a text)\"]\n\n[case.effect]\nstatements = [\"CREATE TYPE floatrange AS RANGE (subtype = float8)\", \"INSERT INTO t VALUES (pg_read_file('x'))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `pg_read_file`, which no effect case may call"),
        },
        LoadTestCase {
            description: "a range type named like a pg_catalog function gives no call the case may make, since the call reaches the built-in first",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a text)\"]\n\n[case.effect]\nstatements = [\"CREATE TYPE pg_read_file AS RANGE (subtype = float8)\", \"INSERT INTO t VALUES (pg_read_file('x'))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `pg_read_file`, which no effect case may call"),
        },
        LoadTestCase {
            description: "two statements joined by `;` are still refused on PostgreSQL",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1); DROP TABLE t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("must be one statement, without `;`"),
        },
        LoadTestCase {
            description: "a `;` inside a string body is still refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a integer) RETURNS integer LANGUAGE sql AS 'SELECT a; SELECT a'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("must be one statement, without `;`"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            observed_problem_in(
                "postgres",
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

#[test]
fn given_a_databricks_effect_case_when_loading_then_its_scope_is_checked_with_the_databricks_parser()
 {
    let test_cases = [
        LoadTestCase {
            description: "a session variable, the time zone and a Delta table partitioned by a column stay inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT, b STRING) USING DELTA PARTITIONED BY (b)\", \"DECLARE VARIABLE v INT DEFAULT 1\"]\n\n[case.effect]\nstatements = [\"SET VAR v = 2\", \"SET TIME ZONE 'UTC'\", \"INSERT INTO t SELECT abs(v), upper('x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a name qualified by a schema reaches outside the case's schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO s.t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "names schema `s`, where an effect case names only objects of the one it runs in",
            ),
        },
        LoadTestCase {
            description: "a name qualified by a catalog reaches outside the case's catalog",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO main.s.t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names an object of a catalog"),
        },
        LoadTestCase {
            description: "read_files of a path outside the case's own volumes is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT * FROM read_files('/x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "names the path `/x`, where an effect case names only files of its own volumes",
            ),
        },
        LoadTestCase {
            description: "the caller's identity would land in public evidence",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT current_user()\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `current_user`, which no effect case may call"),
        },
        LoadTestCase {
            description: "the session's time zone may be read, so a case can store what CURRENT_TIMEZONE returns",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET TIME ZONE 'Asia/Kolkata'\", \"INSERT INTO t SELECT current_timezone() AS a\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "GRANT is no statement an effect case runs",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"GRANT SELECT ON TABLE t TO u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a grant statement, which an effect case may not run"),
        },
        LoadTestCase {
            description: "USE leaves the case's schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"USE SCHEMA s\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("`USE SCHEMA s` names schema or catalog `s`"),
        },
        LoadTestCase {
            description: "a table at a location reaches files outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) LOCATION '/x'\"]\nstate = [{ table = \"u\" }]",
            expected_problem: Some("creates a table with a location"),
        },
        LoadTestCase {
            description: "a table of another format reaches files outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) USING CSV\"]\nstate = [{ table = \"u\" }]",
            expected_problem: Some("creates a table with a location"),
        },
        LoadTestCase {
            description: "a setting outside the effect settings changes how every later statement reads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET spark.sql.shuffle.partitions = 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets or resets something other than the time zone"),
        },
        LoadTestCase {
            description: "a materialized view in the case's schema over its own table may be created, refreshed in full, scheduled and dropped",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE MATERIALIZED VIEW IF NOT EXISTS mv AS SELECT a FROM t\", \"CREATE OR REPLACE MATERIALIZED VIEW mv REFRESH POLICY INCREMENTAL AS SELECT a FROM t\", \"REFRESH MATERIALIZED VIEW mv FULL\", \"ALTER MATERIALIZED VIEW mv ADD SCHEDULE EVERY 1 HOUR\", \"ALTER MATERIALIZED VIEW mv DROP SCHEDULE\", \"DROP MATERIALIZED VIEW IF EXISTS mv\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a materialized view may live in a schema the case creates, over that schema's table",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\", \"CREATE TABLE s1.t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE MATERIALIZED VIEW s1.mv AS SELECT a FROM s1.t\", \"REFRESH MATERIALIZED VIEW s1.mv\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a materialized view created in another schema is outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE MATERIALIZED VIEW other.mv AS SELECT 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "names schema `other`, where an effect case names only objects of the one it runs in",
            ),
        },
        LoadTestCase {
            description: "a materialized view over another schema's table reads outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE MATERIALIZED VIEW mv AS SELECT a FROM other.t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "names schema `other`, where an effect case names only objects of the one it runs in",
            ),
        },
        LoadTestCase {
            description: "refreshing another schema's materialized view runs a pipeline outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"REFRESH MATERIALIZED VIEW other.mv FULL\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "names schema `other`, where an effect case names only objects of the one it runs in",
            ),
        },
        LoadTestCase {
            description: "altering another catalog's materialized view runs a pipeline outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ALTER MATERIALIZED VIEW main.other.mv DROP SCHEDULE\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names an object of a catalog"),
        },
        LoadTestCase {
            description: "an asynchronous refresh outlives the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE MATERIALIZED VIEW mv AS SELECT a FROM t\", \"REFRESH MATERIALIZED VIEW mv ASYNC\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("runs REFRESH MATERIALIZED VIEW with an option other than"),
        },
        LoadTestCase {
            description: "a cron schedule is no schedule an effect case sets",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE MATERIALIZED VIEW mv AS SELECT a FROM t\", \"ALTER MATERIALIZED VIEW mv ADD SCHEDULE CRON '0 0 * * * ?'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("runs ALTER MATERIALIZED VIEW with an option other than"),
        },
        LoadTestCase {
            description: "a materialized view's properties are refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE MATERIALIZED VIEW mv TBLPROPERTIES ('k' = 'v') AS SELECT a FROM t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("runs CREATE MATERIALIZED VIEW with an option other than"),
        },
        LoadTestCase {
            description: "a Hive-format table stored in the case's schema, delimited or not, stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) STORED AS PARQUET\", \"CREATE TABLE w (a INT, b STRING) ROW FORMAT DELIMITED FIELDS TERMINATED BY ',' STORED AS TEXTFILE\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a Hive-format table may live in a schema the case creates",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE s1.u (a INT) STORED AS ORC\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a Hive-format table in another schema is outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE other.u (a INT) STORED AS PARQUET\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "names schema `other`, where an effect case names only objects of the one it runs in",
            ),
        },
        LoadTestCase {
            description: "a Hive-format table at a location reaches files outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) STORED AS PARQUET LOCATION '/x'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates a table with a location"),
        },
        LoadTestCase {
            description: "a SerDe class runs code outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) ROW FORMAT SERDE 'org.example.Serde' STORED AS TEXTFILE\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates a table with a location"),
        },
        LoadTestCase {
            description: "a table's own TBLPROPERTIES, set at creation and later, stay inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) TBLPROPERTIES ('delta.appendOnly' = 'true', 'k' = 1)\", \"ALTER TABLE t SET TBLPROPERTIES ('k' = 'v')\", \"ALTER TABLE t UNSET TBLPROPERTIES ('k')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a table property `path` names a location",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) TBLPROPERTIES ('path' = 'x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "sets or unsets the table property `path`, which names an owner or a location",
            ),
        },
        LoadTestCase {
            description: "a table property holding a path",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) TBLPROPERTIES ('k' = '/tmp/x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets the table property `k` to an address or a path"),
        },
        LoadTestCase {
            description: "a table property holding an s3 URI",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) TBLPROPERTIES ('k' = 's3://b/x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets the table property `k` to an address or a path"),
        },
        LoadTestCase {
            description: "a table property holding an abfss URI",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) TBLPROPERTIES ('k' = 'abfss://b/x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets the table property `k` to an address or a path"),
        },
        LoadTestCase {
            description: "a table property holding a gs URI",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) TBLPROPERTIES ('k' = 'gs://b/x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets the table property `k` to an address or a path"),
        },
        LoadTestCase {
            description: "a table property holding a dbfs path without a slash, in any case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) TBLPROPERTIES ('k' = 'DBFS:tmp')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets the table property `k` to an address or a path"),
        },
        LoadTestCase {
            description: "a view property holding a path",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE VIEW v TBLPROPERTIES ('k' = '/tmp/x') AS SELECT a FROM t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets the view property `k` to an address or a path"),
        },
        LoadTestCase {
            description: "a table property value of adjacent literals, read as one, is not read",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) TBLPROPERTIES ('k' = '' '/tmp/x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "gives a table property a key or a value that is not one literal or name",
            ),
        },
        LoadTestCase {
            description: "ALTER TABLE SET TBLPROPERTIES of a path key",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t SET TBLPROPERTIES ('path' = 'x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets or unsets the table property `path`"),
        },
        LoadTestCase {
            description: "ALTER TABLE SET TBLPROPERTIES of a URI value, written without `=`",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t SET TBLPROPERTIES (k 's3://b/x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets the table property `k` to an address or a path"),
        },
        LoadTestCase {
            description: "ALTER TABLE UNSET TBLPROPERTIES of a path key",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t UNSET TBLPROPERTIES IF EXISTS ('path')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets or unsets the table property `path`"),
        },
        LoadTestCase {
            description: "a Hive format name is no format `USING` may give",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) USING TEXTFILE\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates a table with a location"),
        },
        LoadTestCase {
            description: "a comment on a schema is outside the case's tables",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"COMMENT ON SCHEMA other IS 'x'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("comments on a SCHEMA"),
        },
        LoadTestCase {
            description: "a comment on a column may name another schema's table",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"COMMENT ON COLUMN other.t.a IS 'x'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("comments on a COLUMN"),
        },
        LoadTestCase {
            description: "an insert into a directory writes files outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT OVERWRITE DIRECTORY '/tmp/x' USING parquet SELECT 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("writes files to a directory"),
        },
        LoadTestCase {
            description: "a table's location reaches outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t SET LOCATION '/mnt/x'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("runs an action other than"),
        },
        LoadTestCase {
            description: "a table's owner is outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t OWNER TO u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("runs an action other than"),
        },
        LoadTestCase {
            description: "a view's owner is outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ALTER VIEW v OWNER TO u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("runs an action other than"),
        },
        LoadTestCase {
            description: "a SQL function named as the case's own may be created in its schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f() RETURNS INT RETURN 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "the setup is checked too",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"GRANT SELECT ON TABLE t TO u\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a grant statement"),
        },
        LoadTestCase {
            description: "a function declaring its language SQL is a SQL function too",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a INT) RETURNS INT LANGUAGE SQL RETURN a + 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "dropping a function of the case's schema stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1\"]\n\n[case.effect]\nstatements = [\"DROP FUNCTION f\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a SQL function a Databricks case creates may be called",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (f(1))\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a relation's read options may change the rows it reads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT a FROM u WITH (readChangeFeed = true)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("passes options to a relation"),
        },
        LoadTestCase {
            description: "a probe reads only the case's schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"s.t\" }]",
            expected_problem: Some("the probe of `s.t` names a schema"),
        },
        LoadTestCase {
            description: "properties set on a schema the case creates stay inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"ALTER SCHEMA s1 SET DBPROPERTIES ('k' = 'v')\", \"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a schema created with a comment, a collation and properties stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE SCHEMA s1 COMMENT 'c' DEFAULT COLLATION UTF8_LCASE WITH DBPROPERTIES ('k' = 'v')\", \"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a schema property naming an owner is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"ALTER SCHEMA s1 SET DBPROPERTIES ('owner' = 'x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets or unsets the schema property `owner`"),
        },
        LoadTestCase {
            description: "a schema property holding a path is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE SCHEMA s1 WITH DBPROPERTIES ('k' = 's3://b/p')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets the schema property `k` to an address or a path"),
        },
        LoadTestCase {
            description: "a schema property holding an address is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"ALTER SCHEMA s1 SET DBPROPERTIES ('k' = 'a@b')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets the schema property `k` to an address or a path"),
        },
        LoadTestCase {
            description: "changing a schema's owner names someone outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"ALTER SCHEMA s1 OWNER TO u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "on a schema, which names an owner, a location or tags outside the case",
            ),
        },
        LoadTestCase {
            description: "USE of a schema the case creates moves later statements into it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"USE SCHEMA s1\", \"CREATE TABLE t (a INT)\", \"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a setting the list does not name, the shuffle partitions, is no setting an effect case may change",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET spark.sql.shuffle.partitions = 10\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets or resets something other than the time zone"),
        },
        LoadTestCase {
            description: "SET without a value reads a setting",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET ansi_mode\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets or resets something other than the time zone"),
        },
        LoadTestCase {
            description: "resetting a setting outside the effect settings is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"RESET spark.sql.shuffle.partitions\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets or resets something other than the time zone"),
        },
        LoadTestCase {
            description: "ANSI mode and the time parser policy may be set and reset",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SET ANSI_MODE = false\", \"SET LEGACY_TIME_PARSER_POLICY = LEGACY\", \"RESET ANSI_MODE\", \"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "the partition size may be set under the key its page documents",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SET MAX_FILE_PARTITION_BYTES = 64mb\", \"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a clone in a case recording the rows it returns names the run in its history",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u SHALLOW CLONE t\", \"INSERT INTO t VALUES (1)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "clones a table in a case recording the rows its statements return",
            ),
        },
        LoadTestCase {
            description: "a clone in a case not recording returned rows stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u SHALLOW CLONE t\", \"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "analyzing every table of a schema reads outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"ANALYZE TABLES IN other COMPUTE STATISTICS\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("which an effect case may not run"),
        },
        LoadTestCase {
            description: "each statement of BEGIN ATOMIC is judged as the case's own",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"BEGIN ATOMIC INSERT INTO t VALUES (1); UPDATE t SET a = 2; END\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a statement inside BEGIN ATOMIC is refused as it would be alone",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"BEGIN ATOMIC GRANT SELECT ON TABLE t TO u; END\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is a grant statement, which an effect case may not run"),
        },
        LoadTestCase {
            description: "a name inside BEGIN ATOMIC still reaches only the case's schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN ATOMIC INSERT INTO other.t VALUES (1); END\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema `other`"),
        },
        LoadTestCase {
            description: "the statement of an EXECUTE IMMEDIATE literal is judged as the case's own",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"EXECUTE IMMEDIATE 'INSERT INTO t VALUES (1)'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "the statement of an EXECUTE IMMEDIATE literal is refused as it would be alone",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"EXECUTE IMMEDIATE \\\"INSERT INTO t SELECT * FROM read_files('/x')\\\"\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "names the path `/x`, where an effect case names only files of its own volumes",
            ),
        },
        LoadTestCase {
            description: "a literal holding a doubled quote is read as several joined literals, whose statement the case cannot judge",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"EXECUTE IMMEDIATE 'INSERT INTO t SELECT * FROM read_files(''/x'')'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("something other than one string literal"),
        },
        LoadTestCase {
            description: "a function an EXECUTE IMMEDIATE literal calls is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"EXECUTE IMMEDIATE \\\"INSERT INTO t SELECT current_user()\\\"\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `current_user`, which no effect case may call"),
        },
        LoadTestCase {
            description: "EXECUTE IMMEDIATE of a variable runs a statement the case cannot judge",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"DECLARE VARIABLE v STRING DEFAULT 'SELECT 1'\"]\n\n[case.effect]\nstatements = [\"EXECUTE IMMEDIATE v\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("of something other than one string literal"),
        },
        LoadTestCase {
            description: "EXECUTE IMMEDIATE with arguments runs a statement the case cannot judge",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"EXECUTE IMMEDIATE 'INSERT INTO t VALUES (?)' USING 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("of something other than one string literal"),
        },
        LoadTestCase {
            description: "EXECUTE IMMEDIATE inside BEGIN ATOMIC holds names the recorder cannot mark",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"BEGIN ATOMIC EXECUTE IMMEDIATE 'INSERT INTO t VALUES (1)'; END\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("inside BEGIN ATOMIC, where the recorder cannot mark"),
        },
        LoadTestCase {
            description: "SHOW inside BEGIN ATOMIC returns rows nothing records",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"BEGIN ATOMIC SHOW TABLES; END\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "which only a statement under test of a case recording the rows it returns may run",
            ),
        },
        LoadTestCase {
            description: "a block that is not atomic is no statement an effect case runs",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"BEGIN INSERT INTO t VALUES (1); END\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("which an effect case may not run"),
        },
        LoadTestCase {
            description: "a table function the case creates may be read",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE FUNCTION f1() RETURNS TABLE (a INT) RETURN SELECT 1\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT * FROM f1()\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a temporary SQL function may be created, refreshed and dropped",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE TEMPORARY FUNCTION f2(a INT) RETURNS INT LANGUAGE SQL RETURN a + 1\", \"INSERT INTO t VALUES (f2(1))\", \"DROP TEMPORARY FUNCTION f2\", \"REFRESH FUNCTION f\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a function in another language runs code outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f(a INT) RETURNS INT LANGUAGE PYTHON AS $$ return a $$\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates a function other than one in SQL named `f` or `f<n>`"),
        },
        LoadTestCase {
            description: "a function of a class runs code outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f AS 'com.example.F'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates a function other than one in SQL named `f` or `f<n>`"),
        },
        LoadTestCase {
            description: "a function named as a built-in could stand for the built-in a case may not call",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION current_user() RETURNS STRING RETURN 'x'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates a function other than one in SQL named `f` or `f<n>`"),
        },
        LoadTestCase {
            description: "a function named as a refused built-in is still refused where called",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT current_user()\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `current_user`, which no effect case may call"),
        },
        LoadTestCase {
            description: "a function created in a schema the case creates is called by a name the recorder cannot mark",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION s1.f(a INT) RETURNS INT RETURN a + 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates a function other than one in SQL named `f` or `f<n>`"),
        },
        LoadTestCase {
            description: "a function the case does not create may be any function of the workspace",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT f3(1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `f3`, which no effect case may call"),
        },
        LoadTestCase {
            description: "a call qualified by a schema names a function the recorder cannot mark",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT s1.f(1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `s1.f`, which no effect case may call"),
        },
        LoadTestCase {
            description: "dropping a function of another schema reaches outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"DROP FUNCTION other.f\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema `other`"),
        },
        LoadTestCase {
            description: "a partition added at a location reaches storage outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT, b STRING) USING DELTA PARTITIONED BY (b)\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t ADD PARTITION (b = 'x') LOCATION '/x'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("runs an action other than changing columns"),
        },
        LoadTestCase {
            description: "a partition added without a location stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT, b STRING) USING DELTA PARTITIONED BY (b)\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t ADD PARTITION (b = 'x')\", \"ALTER TABLE t DROP PARTITION (b = 'x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "uncaching another schema's table changes the warehouse's cache outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"UNCACHE TABLE other.y\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("uncaches a table named with its schema"),
        },
        LoadTestCase {
            description: "caching another schema's table reaches outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CACHE TABLE other.y\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("caches a table named with its schema"),
        },
        LoadTestCase {
            description: "caching and uncaching the case's own table stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CACHE TABLE t\", \"UNCACHE TABLE IF EXISTS t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "USE CATALOG of a catalog the case creates stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE CATALOG c1\"]\n\n[case.effect]\nstatements = [\"USE CATALOG c1\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "USE of a schema qualified by a catalog moves the probes to another catalog",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE CATALOG c1\", \"CREATE SCHEMA c1.s1\"]\n\n[case.effect]\nstatements = [\"USE c1.s1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("uses a catalog or a schema the case does not create"),
        },
        LoadTestCase {
            description: "USE of a catalog the case creates, read as a schema, is no schema of the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE CATALOG c1\"]\n\n[case.effect]\nstatements = [\"USE c1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("uses a catalog or a schema the case does not create"),
        },
        LoadTestCase {
            description: "an unquoted owner key is a schema property naming an owner",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"ALTER SCHEMA s1 SET DBPROPERTIES (owner = 'x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets or unsets the schema property `owner`"),
        },
        LoadTestCase {
            description: "an unquoted location key is a schema property naming a location",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE SCHEMA s1 WITH DBPROPERTIES (location = 'x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets or unsets the schema property `location`"),
        },
        LoadTestCase {
            description: "unsetting an unquoted owner key is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"ALTER SCHEMA s1 UNSET DBPROPERTIES (owner)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets or unsets the schema property `owner`"),
        },
        LoadTestCase {
            description: "DROP TEMPORARY TABLE of the case's own temporary table stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE TEMPORARY TABLE u (a INT)\"]\n\n[case.effect]\nstatements = [\"DROP TEMPORARY TABLE u\", \"DROP TEMP TABLE IF EXISTS u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "DROP TEMPORARY TABLE of another schema's table is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"DROP TEMPORARY TABLE IF EXISTS other.u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema `other`"),
        },
        LoadTestCase {
            description: "OPTIONS of a Delta table's own key stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) USING DELTA OPTIONS ('sqb.note' 'kept')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "OPTIONS naming a path is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) USING DELTA OPTIONS ('path' = 'x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("options other than a Delta table's own keys and values"),
        },
        LoadTestCase {
            description: "OPTIONS holding a path value is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) USING DELTA OPTIONS ('k' = '/tmp/x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("options other than a Delta table's own keys and values"),
        },
        LoadTestCase {
            description: "OPTIONS without USING DELTA is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE TABLE u (a INT) OPTIONS ('k' = 'v')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("options other than a Delta table's own keys and values"),
        },
        LoadTestCase {
            description: "ANALYZE TABLES of the current schema, as the parser names it with COMPUTE STATISTICS, stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"ANALYZE TABLES COMPUTE STATISTICS\", \"ANALYZE TABLES COMPUTE STATISTICS NOSCAN\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "ANALYZE TABLES IN a schema the case creates stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"ANALYZE TABLES IN s1 COMPUTE STATISTICS\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "ANALYZE TABLES FROM a schema the case does not create is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"ANALYZE TABLES FROM s1 COMPUTE STATISTICS\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("which an effect case may not run"),
        },
        LoadTestCase {
            description: "SET STATEMENT_TIMEOUT stays inside the case's session",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SET STATEMENT_TIMEOUT = 3600\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a bare SET STATEMENT_TIMEOUT reads a setting, which is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SET STATEMENT_TIMEOUT\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("or reads a setting other than the query tags"),
        },
        LoadTestCase {
            description: "SET QUERY_TAGS read in a case not recording returned rows is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SET QUERY_TAGS\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("or reads a setting other than the query tags"),
        },
        LoadTestCase {
            description: "SET and SET -v list the settings in a case not recording them",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SET\", \"SET -v\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "CACHE SELECT of the case's table stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CACHE SELECT a FROM t WHERE a > 0\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "CACHE SELECT of another schema's table is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CACHE SELECT a FROM other.t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema `other`"),
        },
        LoadTestCase {
            description: "CACHE SELECT calling a function outside the list is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CACHE SELECT a FROM t WHERE current_user() = 'x'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `current_user`"),
        },
        LoadTestCase {
            description: "CLEAR CACHE stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CLEAR CACHE\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "USE CATALOG of a catalog the case does not create is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"USE CATALOG main\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("uses a catalog or a schema the case does not create"),
        },
        LoadTestCase {
            description: "SET CATALOG of a quoted catalog the case does not create is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SET CATALOG 'main'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("uses a catalog or a schema the case does not create"),
        },
        LoadTestCase {
            description: "REFRESH of a path reaches files outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"REFRESH '/tmp/x'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "names the path `/tmp/x`, where an effect case names only files of its own volumes",
            ),
        },
        LoadTestCase {
            description: "a volume of the case's schema, files written into it and read back, and the connector's staging directory stay inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE VOLUME v1\"]\n\n[case.effect]\nstatements = [\"INSERT OVERWRITE DIRECTORY '/Volumes/<home_catalog>/<case_schema>/v1/d1' USING CSV SELECT a FROM t\", \"INSERT INTO t SELECT a FROM read_files('/Volumes/<home_catalog>/<case_schema>/v1/d1', format => 'csv')\", \"PUT '<staging>/t.csv' INTO '/Volumes/<home_catalog>/<case_schema>/v1/u/t.csv' OVERWRITE\", \"LIST '/Volumes/<home_catalog>/<case_schema>/v1/'\", \"DROP VOLUME v1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a volume path climbing out of the volume is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"LIST '/Volumes/<home_catalog>/<case_schema>/v1/../x'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "names the path `/Volumes/<home_catalog>/<case_schema>/v1/../x`",
            ),
        },
        LoadTestCase {
            description: "a staged file outside the staging directory is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"PUT '/etc/passwd' INTO '/Volumes/<home_catalog>/<case_schema>/v1/p'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names the path `/etc/passwd`"),
        },
        LoadTestCase {
            description: "an external volume at a location is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE EXTERNAL VOLUME v1 LOCATION 's3://b/p'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is CREATE EXTERNAL VOLUME, which an effect case may not run"),
        },
        LoadTestCase {
            description: "giving a volume an owner is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE VOLUME v1\"]\n\n[case.effect]\nstatements = [\"ALTER VOLUME v1 SET OWNER TO `x`\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("gives `SET OWNER TO`"),
        },
        LoadTestCase {
            description: "SHOW VOLUMES of a schema the case does not create is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SHOW VOLUMES IN other\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names a schema other than one the case creates in `IN`"),
        },
        LoadTestCase {
            description: "a column mask set to the case's own function, then dropped, stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT, b STRING)\", \"CREATE FUNCTION f1(b STRING) RETURNS STRING RETURN '***'\"]\n\n[case.effect]\nstatements = [\"ALTER TABLE t ALTER COLUMN b SET MASK f1\", \"ALTER TABLE t ALTER COLUMN b DROP MASK\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a column mask set to a built-in is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT, b STRING)\"]\n\n[case.effect]\nstatements = [\"ALTER STREAMING TABLE st ALTER COLUMN b SET MASK upper\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets a mask other than a function the case creates"),
        },
        LoadTestCase {
            description: "SET PATH to the system's and the current schema's functions stays inside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SET PATH = SYSTEM_PATH, CURRENT_SCHEMA\", \"SET PATH = DEFAULT_PATH\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "SET PATH naming another schema is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SET PATH = workspace.default\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("sets or resets something other than the time zone"),
        },
        LoadTestCase {
            description: "CREATE FUNCTION AS a class other than a Hive built-in is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"CREATE FUNCTION f2 AS 'com.example.X'\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("creates a function other than one in SQL named `f` or `f<n>`"),
        },
        LoadTestCase {
            description: "COPY INTO with a credential other than the case's own is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"COPY INTO t WITH (CREDENTIAL foo) FROM '/Volumes/<home_catalog>/<case_schema>/v1/d' FILEFORMAT = CSV\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names a credential other than the case's own `c<n>`"),
        },
        LoadTestCase {
            description: "a write to a local directory is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"INSERT OVERWRITE LOCAL DIRECTORY '/Volumes/<home_catalog>/<case_schema>/v1/d' USING CSV SELECT a FROM t\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("writes files to a local directory, outside the case"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            observed_problem_in(
                "databricks",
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

#[test]
fn given_an_effect_case_when_its_warehouse_checks_no_effect_scope_then_it_is_refused() {
    let test_cases = [
        DialectLoadTestCase {
            description: "Snowflake records no effect cases",
            dialect: "snowflake",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("this warehouse's evidence records no effect cases"),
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

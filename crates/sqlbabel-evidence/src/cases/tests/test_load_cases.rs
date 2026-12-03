use crate::cases::tests::helpers::{
    load_listed, observed_problem, observed_problem_in, pending_effects_in, row_source_count,
    row_source_ordinal, source_sql_of,
};
use crate::cases::tests::test_types::{
    DialectLoadTestCase, ListedDivergenceTestCase, LoadTestCase, PendingProbeTestCase,
    RowOrdinalTestCase, RowSourceTestCase, SourceSqlTestCase,
};

#[test]
fn given_case_file_when_loading_then_format_and_policy_rules_are_enforced() {
    let test_cases = [
        LoadTestCase {
            description: "the base file loads",
            replace: "",
            with: "",
            expected_problem: None,
        },
        LoadTestCase {
            description: "an unknown key is rejected",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\ntolerance = 1",
            expected_problem: Some("unknown field `tolerance`"),
        },
        LoadTestCase {
            description: "a category's required inputs must be covered",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\"]",
            expected_problem: Some("category `string` requires inputs no case covers: empty"),
        },
        LoadTestCase {
            description: "a family no divergence gives a float limit is rejected",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nfamily = \"small-integers\"",
            expected_problem: Some(
                "no divergence declares a float limit for the family `small-integers`",
            ),
        },
        LoadTestCase {
            description: "a clock bound on a case that keeps no values is rejected",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nclock = \"statement\"\nvalues = false",
            expected_problem: Some(
                "a clock bound is only for an expression or query whose values are compared",
            ),
        },
        LoadTestCase {
            description: "a clock bound is read only as `statement`",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nclock = \"transaction\"",
            expected_problem: Some("unknown variant `transaction`"),
        },
        LoadTestCase {
            description: "an unknown category is rejected",
            replace: "category = \"string\"",
            with: "category = \"dates\"",
            expected_problem: Some("unknown category `dates`"),
        },
        LoadTestCase {
            description: "an unknown session profile is rejected",
            replace: "session_profile = \"utc-v1\"",
            with: "session_profile = \"local\"",
            expected_problem: Some("unknown session profile `local`"),
        },
        LoadTestCase {
            description: "a query needs a declared row order",
            replace: "order = \"ordered\"",
            with: "",
            expected_problem: Some("a query needs `order = \"ordered\"` or `\"bag\"`"),
        },
        LoadTestCase {
            description: "rows need one value per column",
            replace: "[\"''\", \"'wrap'\"]",
            with: "[\"''\"]",
            expected_problem: Some("every row needs one value per column"),
        },
        LoadTestCase {
            description: "a function needs exactly one return form",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\n\n[[case.function]]\nname = \"wrapped\"\narguments = [{ name = \"t\", type = \"VARCHAR\" }]\nbody = \"t\"",
            expected_problem: Some(
                "function `wrapped`: needs exactly one of `returns` and `returns_table`",
            ),
        },
        LoadTestCase {
            description: "a function body cannot hold its dollar quote",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\n\n[[case.function]]\nname = \"wrapped\"\narguments = [{ name = \"t\", type = \"VARCHAR\" }]\nreturns = \"VARCHAR\"\nbody = \"'$$'\"",
            expected_problem: Some("function `wrapped`: needs a body without `$$`"),
        },
        LoadTestCase {
            description: "case ids are unique per file",
            replace: "id = \"sorted\"",
            with: "id = \"concat\"",
            expected_problem: Some("repeats a case id"),
        },
        LoadTestCase {
            description: "a canonical spelling outside an equivalence file is rejected",
            replace: "expression = \"CONCAT(a, b)\"",
            with: "expression = \"CONCAT(a, b)\"\ncanonical = \"a || b\"",
            expected_problem: Some("`canonical` belongs only in equivalence files"),
        },
        LoadTestCase {
            description: "a file of typing cases loads",
            replace: "session_profile = \"utc-v1\"",
            with: "session_profile = \"utc-v1\"\nevidence = \"typing\"",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a typing case may keep no values",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nevidence = \"typing\"\nvalues = false",
            expected_problem: None,
        },
        LoadTestCase {
            description: "an unknown evidence kind is rejected",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nevidence = \"values\"",
            expected_problem: Some("unknown variant `values`"),
        },
        LoadTestCase {
            description: "only a typing case may keep no values",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nvalues = false",
            expected_problem: Some("only a typing case may record no values"),
        },
        LoadTestCase {
            description: "a typing case cannot expect a divergence",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nevidence = \"typing\"\nexpected_divergence = \"overflow\"",
            expected_problem: Some("a typing case has no DuckDB result to diverge"),
        },
        LoadTestCase {
            description: "setup of per-run objects, variables and session parameters loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "query = \"SELECT a FROM input JOIN {{run_database}}.{{run_schema}}.t USING (a) ORDER BY a\"\nsetup = [\"CREATE TABLE t (a VARCHAR)\", \"insert  into t VALUES ('a')\", \"SET (lo, hi) = (1, 2)\", \"ALTER SESSION SET WEEK_START = 1\"]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a setup statement outside the allowed kinds is rejected",
            replace: "order = \"ordered\"",
            with: "order = \"ordered\"\nsetup = [\"GRANT USAGE ON DATABASE d TO ROLE r\"]",
            expected_problem: Some(
                "setup statement `GRANT USAGE ON DATABASE d TO ROLE r` is not CREATE TABLE, VIEW, TYPE or SEMANTIC VIEW, INSERT INTO, SET, UNSET or ALTER SESSION",
            ),
        },
        LoadTestCase {
            description: "ALTER SESSION of a parameter the profile sets is rejected",
            replace: "order = \"ordered\"",
            with: "order = \"ordered\"\nsetup = [\"alter session set timezone = 'America/New_York'\"]",
            expected_problem: Some(
                "setup statement `alter session set timezone = 'America/New_York'` changes `TIMEZONE`, which the session profile sets or pins",
            ),
        },
        LoadTestCase {
            description: "ALTER SESSION UNSET of a parameter the profile sets is rejected",
            replace: "order = \"ordered\"",
            with: "order = \"ordered\"\nsetup = [\"ALTER SESSION UNSET TIMEZONE\"]",
            expected_problem: Some(
                "setup statement `ALTER SESSION UNSET TIMEZONE` changes `TIMEZONE`, which the session profile sets or pins",
            ),
        },
        LoadTestCase {
            description: "setup beside a case function is rejected",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nsetup = [\"SET x = 1\"]\n\n[[case.function]]\nname = \"wrapped\"\narguments = [{ name = \"t\", type = \"VARCHAR\" }]\nreturns = \"VARCHAR\"\nbody = \"t\"",
            expected_problem: Some("a case with `setup` cannot also define functions"),
        },
        LoadTestCase {
            description: "a setup entry holding two statements is rejected",
            replace: "order = \"ordered\"",
            with: "order = \"ordered\"\nsetup = [\"SET x = 1; DROP TABLE t\"]",
            expected_problem: Some(
                "setup statement `SET x = 1; DROP TABLE t` must be one statement, without `;`",
            ),
        },
        LoadTestCase {
            description: "an unknown placeholder is rejected",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "query = \"SELECT a FROM {{other_database}}.s.t ORDER BY a\"\nsetup = [\"SET x = 1\"]",
            expected_problem: Some("unknown placeholder `{{other_database}}`"),
        },
        LoadTestCase {
            description: "a placeholder in a case without setup is rejected",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "query = \"SELECT a FROM {{run_database}}.{{run_schema}}.t ORDER BY a\"",
            expected_problem: Some("placeholder `{{run_database}}` needs a case with `setup`"),
        },
        LoadTestCase {
            description: "an equivalence file needs a canonical spelling for every case",
            replace: "session_profile = \"utc-v1\"",
            with: "session_profile = \"utc-v1\"\nequivalence = \"concat_operator\"",
            expected_problem: Some("an equivalence case needs its `canonical` spelling"),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            observed_problem(
                test_case.replace,
                test_case.with,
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
            description: "RESET ALL is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"RESET ALL\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is utility_statement SET"),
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
            description: "a materialized view is no object an effect case creates",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE MATERIALIZED VIEW mv AS SELECT 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("which an effect case may not run"),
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
            description: "a function reading files is no function an effect case may call",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT * FROM read_files('/x')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("calls `read_files`, which no effect case may call"),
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
            description: "a materialized view runs a pipeline outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE MATERIALIZED VIEW v AS SELECT 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("is CREATE MATERIALIZED VIEW, which an effect case may not run"),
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
            description: "a statement timeout is no setting an effect case may change",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SET STATEMENT_TIMEOUT = 10\"]\nstate = [{ table = \"t\" }]",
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
            expected_problem: Some("calls `read_files`, which no effect case may call"),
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
fn given_a_databricks_effect_case_recording_returned_rows_when_loading_then_it_reaches_only_its_own_schemas_and_catalogs()
 {
    let test_cases = [
        LoadTestCase {
            description: "the rows SHOW SCHEMAS returns, through a pattern naming the schema the case creates, are recorded",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"SHOW SCHEMAS LIKE 's1'\", \"INSERT INTO t VALUES (1)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a table of a schema the case creates may be named with its schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\", \"CREATE TABLE s1.u (s1 INT)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT s1 FROM s1.u\", \"DESCRIBE TABLE s1.u\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a pattern matching more than the schema the case creates lists other runs' schemas",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"SHOW SCHEMAS LIKE 's*'\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("without a pattern naming exactly one the case creates"),
        },
        LoadTestCase {
            description: "SHOW SCHEMAS without a pattern lists the workspace's schemas",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"SHOW SCHEMAS\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("without a pattern naming exactly one the case creates"),
        },
        LoadTestCase {
            description: "SHOW CATALOGS through a pattern naming the catalog the case creates is recorded",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE CATALOG c1\"]\n\n[case.effect]\nstatements = [\"SHOW CATALOGS LIKE 'c1'\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a schema the case does not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"SHOW TABLES IN s2\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema or catalog `s2`"),
        },
        LoadTestCase {
            description: "a schema named otherwise than s<n> is never the case's own",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SHOW TABLES IN other\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema or catalog `other`"),
        },
        LoadTestCase {
            description: "a table qualified by a schema the case does not create is outside it",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"INSERT INTO s2.t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("names schema `s2`"),
        },
        LoadTestCase {
            description: "SHOW in a case not recording the rows it returns would count only its outcome",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SHOW TABLES\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "which only a statement under test of a case recording the rows it returns may run",
            ),
        },
        LoadTestCase {
            description: "SHOW in the setup returns rows nothing records",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"SHOW TABLES\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "which only a statement under test of a case recording the rows it returns may run",
            ),
        },
        LoadTestCase {
            description: "a column qualified by a schema the case creates would stop resolving once the recorder renames the schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\", \"CREATE TABLE s1.u (a INT)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT s1.u.a FROM s1.u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "qualifies a column with `s1`, a schema or catalog the case creates",
            ),
        },
        LoadTestCase {
            description: "a column qualified by a catalog the case creates is refused at its first qualifier",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE CATALOG c1\", \"CREATE SCHEMA c1.s1\", \"CREATE TABLE c1.s1.u (a INT)\"]\n\n[case.effect]\nstatements = [\"UPDATE c1.s1.u SET a = c1.s1.u.a + 1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "qualifies a column with `c1`, a schema or catalog the case creates",
            ),
        },
        LoadTestCase {
            description: "a two-part column qualified by a table alias named like the case's schema still passes",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\", \"CREATE TABLE s1.u (a INT)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT s1.a FROM s1.u AS s1\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a struct field read through a table's column is no schema qualifier",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE TABLE u (b STRUCT<c: INT>)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t SELECT u.b.c FROM u\"]\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "DESCRIBE SCHEMA reads the schema's owner and storage location",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"DESCRIBE SCHEMA s1\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("describes something other than a table or a query"),
        },
        LoadTestCase {
            description: "DESCRIBE EXTENDED reads the table's owner and storage",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"DESCRIBE TABLE EXTENDED t\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("or describes it extended"),
        },
        LoadTestCase {
            description: "SHOW FUNCTIONS lists objects outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"SHOW FUNCTIONS\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("shows FUNCTIONS, outside the case's own objects"),
        },
        LoadTestCase {
            description: "a schema created at a location reaches outside the case",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"CREATE SCHEMA s1 LOCATION '/x'\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "creates a schema with a location, which reaches outside the case",
            ),
        },
        LoadTestCase {
            description: "a statement holding the recorder's mark is refused",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a STRING)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES ('{{s1}}')\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some("opens the recorder's marks"),
        },
        LoadTestCase {
            description: "an effect case gives `order` only for the rows it records",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\norder = \"ordered\"\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_problem: Some(
                "only an effect case recording the rows its statements return gives their `order`",
            ),
        },
        LoadTestCase {
            description: "DESCRIBE QUERY returns its columns in order, which the case declares",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\norder = \"ordered\"\nsetup = [\"CREATE TABLE t (a INT, b STRING)\"]\n\n[case.effect]\nstatements = [\"DESCRIBE QUERY SELECT b, a FROM t\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "SHOW USER FUNCTIONS lists the functions of the case's schema",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1\"]\n\n[case.effect]\nstatements = [\"SHOW USER FUNCTIONS\", \"INSERT INTO t VALUES (1)\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "SHOW FUNCTIONS lists every built-in of the warehouse's release",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"SHOW FUNCTIONS\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("shows FUNCTIONS, outside the case's own objects"),
        },
        LoadTestCase {
            description: "DESCRIBE FUNCTION names the run's catalog inside text the receipt does not rename",
            replace: "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE FUNCTION f(a INT) RETURNS INT RETURN a + 1\"]\n\n[case.effect]\nstatements = [\"DESCRIBE FUNCTION f\"]\nreturning = true\nstate = [{ table = \"t\" }]",
            expected_problem: Some("describes something other than a table or a query"),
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

#[test]
fn given_case_when_expanding_then_inputs_become_typed_rows_before_the_case_sql() {
    let test_cases = [
        SourceSqlTestCase {
            description: "an expression is evaluated per row in input order",
            reference: "string/concat.toml#concat",
            dialect: "snowflake",
            expected_sql: "WITH input AS (\n  \
                SELECT 1 AS ordinal, CAST('gift' AS VARCHAR) AS a, CAST(NULL AS VARCHAR) AS b\n  \
                UNION ALL\n  \
                SELECT 2 AS ordinal, CAST('' AS VARCHAR) AS a, CAST('wrap' AS VARCHAR) AS b\n)\n\
                SELECT CONCAT(a, b) AS value\nFROM input\nORDER BY ordinal",
        },
        SourceSqlTestCase {
            description: "a query follows the input relation unchanged",
            reference: "string/concat.toml#sorted",
            dialect: "snowflake",
            expected_sql: "WITH input AS (\n  \
                SELECT 1 AS ordinal, CAST('b' AS VARCHAR) AS a\n  \
                UNION ALL\n  \
                SELECT 2 AS ordinal, CAST('a' AS VARCHAR) AS a\n)\n\
                SELECT a FROM input ORDER BY a",
        },
        SourceSqlTestCase {
            description: "on Databricks the input rows are one VALUES list of CAST literals, as recorded",
            reference: "string/concat.toml#sorted",
            dialect: "databricks",
            expected_sql: "WITH input AS (SELECT * FROM VALUES (1, CAST('b' AS VARCHAR)), \
                (2, CAST('a' AS VARCHAR)) AS input(ordinal, a)) SELECT a FROM input ORDER BY a",
        },
        SourceSqlTestCase {
            description: "on Databricks an expression is selected over that VALUES list",
            reference: "string/concat.toml#concat",
            dialect: "databricks",
            expected_sql: "WITH input AS (SELECT * FROM VALUES (1, CAST('gift' AS VARCHAR), \
                CAST(NULL AS VARCHAR)), (2, CAST('' AS VARCHAR), CAST('wrap' AS VARCHAR)) \
                AS input(ordinal, a, b)) SELECT CONCAT(a, b) AS value FROM input ORDER BY ordinal",
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            source_sql_of(test_case.reference, test_case.dialect).map(|(sql, _)| sql),
            Some(test_case.expected_sql.to_owned()),
            "{}",
            test_case.description
        );
    }
    let hash =
        |dialect: &str| source_sql_of("string/concat.toml#sorted", dialect).map(|(_, hash)| hash);
    assert_ne!(
        hash("snowflake"),
        hash("databricks"),
        "a case recorded on another warehouse has its own hash"
    );
}

#[test]
fn given_multi_row_cases_when_loading_then_only_row_by_row_results_get_single_row_sources() {
    let test_cases = [
        RowSourceTestCase {
            description: "an expression's result rows follow its input rows",
            reference: "string/concat.toml#concat",
            replace: "",
            with: "",
            expected_rows: Some(2),
        },
        RowSourceTestCase {
            description: "an expression holding a subquery couples rows, so it is not split",
            reference: "string/concat.toml#concat",
            replace: "expression = \"CONCAT(a, b)\"",
            with: "expression = \"CONCAT(a, (SELECT MAX(b) FROM input))\"",
            expected_rows: Some(0),
        },
        RowSourceTestCase {
            description: "a query ordered by another column is not split",
            reference: "string/concat.toml#sorted",
            replace: "",
            with: "",
            expected_rows: Some(0),
        },
        RowSourceTestCase {
            description: "a query over input in order is split",
            reference: "string/concat.toml#sorted",
            replace: "SELECT a FROM input ORDER BY a",
            with: "SELECT a FROM input ORDER BY ordinal",
            expected_rows: Some(2),
        },
        RowSourceTestCase {
            description: "an aggregate couples rows, so it is not split",
            reference: "string/concat.toml#sorted",
            replace: "SELECT a FROM input ORDER BY a",
            with: "SELECT COUNT(a) AS n FROM input ORDER BY ordinal",
            expected_rows: Some(0),
        },
        RowSourceTestCase {
            description: "a window couples rows, so it is not split",
            reference: "string/concat.toml#sorted",
            replace: "SELECT a FROM input ORDER BY a",
            with: "SELECT LAG(a) OVER (ORDER BY ordinal) AS p FROM input ORDER BY ordinal",
            expected_rows: Some(0),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            row_source_count(test_case.reference, (test_case.replace, test_case.with)),
            test_case.expected_rows,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_query_selecting_the_ordinal_when_splitting_rows_then_each_row_keeps_its_ordinal() {
    let test_cases = [
        RowOrdinalTestCase {
            description: "the first row alone is numbered 1",
            row: 0,
            expected_ordinal: Some(1),
        },
        RowOrdinalTestCase {
            description: "the second row alone is numbered 2, as in the whole case",
            row: 1,
            expected_ordinal: Some(2),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            row_source_ordinal(
                "string/concat.toml#sorted",
                (
                    "SELECT a FROM input ORDER BY a",
                    "SELECT ordinal, a FROM input ORDER BY ordinal",
                ),
                test_case.row,
            ),
            test_case.expected_ordinal,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_cases_the_policy_lists_when_loading_then_each_expects_its_divergence_and_the_list_fails_closed()
 {
    let listed = "\n[expected_divergences]\n\"string/concat.toml#sorted\" = \"row_order\"\n";
    let test_cases = [
        ListedDivergenceTestCase {
            description: "no list: the sorted case expects nothing",
            listed: "",
            replace: "",
            with: "",
            expected_divergence: None,
            expected_problem: None,
        },
        ListedDivergenceTestCase {
            description: "the sorted case listed: it expects the listed divergence",
            listed,
            replace: "",
            with: "",
            expected_divergence: Some("row_order"),
            expected_problem: None,
        },
        ListedDivergenceTestCase {
            description: "a listed case that does not exist",
            listed: "\n[expected_divergences]\n\"string/concat.toml#absent\" = \"row_order\"\n",
            replace: "",
            with: "",
            expected_divergence: None,
            expected_problem: Some(
                "expected_divergences: no case string/concat.toml#absent under the cases directory",
            ),
        },
        ListedDivergenceTestCase {
            description: "a listed case that also declares a divergence",
            listed,
            replace: "tags = []",
            with: "expected_divergence = \"row_order\"\ntags = []",
            expected_divergence: None,
            expected_problem: Some(
                "string/concat.toml#sorted: declares expected_divergence and is listed",
            ),
        },
        ListedDivergenceTestCase {
            description: "a listed case naming a divergence the policy does not declare",
            listed: "\n[expected_divergences]\n\"string/concat.toml#sorted\" = \"row_ordre\"\n",
            replace: "",
            with: "",
            expected_divergence: None,
            expected_problem: Some(
                "expected_divergences: string/concat.toml#sorted names unknown divergence `row_ordre`",
            ),
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("directory");
        let loaded = load_listed(
            directory.path(),
            (test_case.replace, test_case.with),
            test_case.listed,
        );
        let divergence = loaded.as_ref().ok().and_then(|cases| {
            cases
                .iter()
                .find(|case| case.reference.ends_with("#sorted"))
                .and_then(|case| case.expected_divergence.clone())
        });
        let problem = loaded.err().unwrap_or_default();
        assert_eq!(
            (divergence.as_deref(), !problem.is_empty()),
            (
                test_case.expected_divergence,
                test_case.expected_problem.is_some()
            ),
            "{}: {problem}",
            test_case.description
        );
        assert!(
            problem.contains(test_case.expected_problem.unwrap_or_default()),
            "{}: {problem}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_effect_case_running_use_when_pending_then_its_probes_read_the_case_schema_by_name()
 {
    let test_cases = [
        PendingProbeTestCase {
            description: "without USE, probes read the session's schema, which is the case's",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }, { catalogue = \"tables\" }]",
            expected_effect: Ok((
                &["INSERT INTO t VALUES (1)"],
                &[
                    "SELECT * FROM t ORDER BY ALL",
                    "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, table_name AS name, comment FROM information_schema.tables WHERE table_schema = current_schema() ORDER BY 1, 2",
                ],
            )),
        },
        PendingProbeTestCase {
            description: "after USE, probes name the case's schema, which the recorder fills in",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\", \"USE SCHEMA s1\"]\nstate = [{ table = \"t\" }, { catalogue = \"tables\" }]",
            expected_effect: Ok((
                &["INSERT INTO t VALUES (1)", "USE SCHEMA {{s1}}"],
                &[
                    "SELECT * FROM {{case_schema}}.t ORDER BY ALL",
                    "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, table_name AS name, comment FROM information_schema.tables WHERE table_schema = '{{case_schema}}' ORDER BY 1, 2",
                ],
            )),
        },
        PendingProbeTestCase {
            description: "a schema the case creates is marked inside BEGIN ATOMIC and inside an EXECUTE IMMEDIATE literal, and USE there qualifies the probes too",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\"]\n\n[case.effect]\nstatements = [\"BEGIN ATOMIC CREATE SCHEMA s1; CREATE TABLE s1.u (a INT); END\", \"EXECUTE IMMEDIATE \\\"INSERT INTO s1.u VALUES (1)\\\"\", \"EXECUTE IMMEDIATE 'USE SCHEMA s1'\"]\nstate = [{ table = \"t\" }]",
            expected_effect: Ok((
                &[
                    "BEGIN ATOMIC CREATE SCHEMA {{s1}}; CREATE TABLE {{s1}}.u (a INT); END",
                    "EXECUTE IMMEDIATE \"INSERT INTO {{s1}}.u VALUES (1)\"",
                    "EXECUTE IMMEDIATE 'USE SCHEMA {{s1}}'",
                ],
                &["SELECT * FROM {{case_schema}}.t ORDER BY ALL"],
            )),
        },
        PendingProbeTestCase {
            description: "a literal escaping a quote cannot carry a mark the recorder rewrites",
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a INT)\", \"CREATE SCHEMA s1\", \"CREATE TABLE s1.u (a STRING)\"]\n\n[case.effect]\nstatements = [\"EXECUTE IMMEDIATE 'INSERT INTO s1.u VALUES (\\\\'x\\\\')'\"]\nstate = [{ table = \"t\" }]",
            expected_effect: Err("inside a literal that escapes characters"),
        },
    ];
    for test_case in test_cases {
        let owned = |items: &[&str]| {
            items
                .iter()
                .map(|item| (*item).to_owned())
                .collect::<Vec<_>>()
        };
        let observed = pending_effects_in(
            "databricks",
            (
                "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []",
                test_case.with,
            ),
            test_case.expected_effect.err(),
        )
        .map(|effects| {
            effects
                .into_iter()
                .next()
                .map(|effect| (effect.statements, effect.probes))
        });
        assert_eq!(
            observed,
            test_case
                .expected_effect
                .map(|(statements, probes)| Some((owned(statements), owned(probes))))
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

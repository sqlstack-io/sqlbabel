//! Verdicts and trees of the PostgreSQL parser, each confirmed against PostgreSQL 18.6.

use serde_json::Value;

use crate::parse::tests::helpers::written;

use crate::parse::main::format_type::format_type;
use crate::parse::main::parse::parse;
use crate::parse::main::parse_strict::parse_strict;
use crate::parse::main::parse_type::parse_type;
use crate::parse::tests::test_types::{
    ExpectedVerdict, FoldTestCase, GapTestCase, ShapeTestCase, SpanTestCase, StrictTestCase,
    TypeTextTestCase, ValueTestCase, VerdictTestCase,
};
use crate::scan::_helpers::scanner::first_gap;

#[test]
fn given_sql_when_parsing_then_the_verdict_is_postgresqls() {
    let test_cases = [
        VerdictTestCase {
            description: "ALTER TYPE's attribute commands take at most three name parts",
            sql: "ALTER TYPE a.b.c.d ADD ATTRIBUTE x int",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER TYPE ADD VALUE keeps any_name, so four parts are accepted",
            sql: "ALTER TYPE a.b.c.d ADD VALUE 'x'",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "OVERRIDING comes only before a query, never before DEFAULT VALUES",
            sql: "INSERT INTO t OVERRIDING USER VALUE DEFAULT VALUES",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "FORMAT JSON after a JSON_ARRAY query is no column label",
            sql: "SELECT JSON_ARRAY(SELECT 1 FORMAT JSON)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "ALTER TEXT SEARCH needs its object kind",
            sql: "ALTER TEXT SEARCH t1 RENAME TO v1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER TYPE DROP VALUE is refused, as gram.y refuses it",
            sql: "ALTER TYPE t DROP VALUE 'a'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "ALTER DOMAIN ADD NOT NULL takes no NOT VALID",
            sql: "ALTER DOMAIN d ADD NOT NULL NOT VALID",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "a publication list cannot start with a bare name",
            sql: "ALTER PUBLICATION p ADD a",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a schema in a publication list takes no row filter",
            sql: "ALTER PUBLICATION p ADD TABLES IN SCHEMA s, t WHERE (x)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER FOREIGN DATA WRAPPER needs an option",
            sql: "ALTER FOREIGN DATA WRAPPER w",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER OPERATOR FAMILY ADD is structured, not opaque",
            sql: "ALTER OPERATOR FAMILY f USING btree ADD OPERATOR 1 < (int, int), FUNCTION 1 f(int, int)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "ALTER FUNCTION takes common_func_opt_item, not LANGUAGE",
            sql: "ALTER FUNCTION f LANGUAGE sql",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER FUNCTION needs at least one option",
            sql: "ALTER FUNCTION f RESTRICT",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "SET CATALOG is refused, as gram.y refuses it",
            sql: "ALTER FUNCTION f SET CATALOG 'x'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "a time zone interval may name only HOUR and MINUTE",
            sql: "ALTER FUNCTION f SET TIME ZONE INTERVAL '1' DAY",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER AGGREGATE takes no function options",
            sql: "ALTER AGGREGATE a(*) IMMUTABLE",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "SET TIME ZONE in a routine is structured, not opaque",
            sql: "CREATE FUNCTION f() RETURNS int SET TIME ZONE 'UTC' RETURN 1",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "ALTER with a word no statement kind allows is refused",
            sql: "ALTER FOO t RENAME TO u",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER TABLE takes at most three name parts, as qualified_name does",
            sql: "ALTER TABLE a.b.c.d ADD COLUMN x int",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER SEQUENCE NO CYCLE is a SeqOptList",
            sql: "ALTER SEQUENCE s NO CYCLE",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "ordered-set VARIADIC types compare after folding, as equal() does",
            sql: "CREATE AGGREGATE a (VARIADIC \"foo\" ORDER BY VARIADIC foo) (sfunc = f, stype = int)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "ordered-set VARIADIC types compare their array bounds",
            sql: "CREATE AGGREGATE a (VARIADIC int4[] ORDER BY VARIADIC int4[3]) (sfunc = f, stype = int)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "an old-style aggregate element name is an IDENT, not a keyword",
            sql: "CREATE AGGREGATE a (sfunc = f, parallel = safe)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a database option names a keyword PostgreSQL lists, or an identifier",
            sql: "CREATE DATABASE d LIMIT 5",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a database option takes a value",
            sql: "CREATE DATABASE d OWNER",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an aggregate argument cannot be OUT (0A000)",
            sql: "CREATE AGGREGATE a (OUT int) (sfunc = f, stype = int)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "a VARIADIC direct argument needs one VARIADIC aggregated argument of the same raw type (0A000)",
            sql: "CREATE AGGREGATE a (VARIADIC int ORDER BY VARIADIC int4) (sfunc = f, stype = int)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "INT and INTEGER are one raw type name, as equal() reads them",
            sql: "CREATE AGGREGATE a (VARIADIC int ORDER BY VARIADIC integer) (sfunc = f, stype = int)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "INT and pg_catalog.int4 are one raw type name",
            sql: "CREATE AGGREGATE a (VARIADIC int ORDER BY VARIADIC pg_catalog.int4) (sfunc = f, stype = int)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "the old-style definition needs = after each name",
            sql: "CREATE AGGREGATE a (sfunc = f, stype)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "OptTemp is one word or pair, so UNLOGGED TEMP is refused",
            sql: "CREATE UNLOGGED TEMP TABLE t (a int)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a TEMP sequence is parsed",
            sql: "CREATE TEMP SEQUENCE s",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "only DROP INDEX may be CONCURRENTLY",
            sql: "DROP TABLE CONCURRENTLY t",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "DROP OWNED has no IF EXISTS, so IF is a role and EXISTS is an error",
            sql: "DROP OWNED BY IF EXISTS a",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "DROP DATABASE takes no drop behavior",
            sql: "DROP DATABASE d CASCADE",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a role option gram.y does not know is refused (42601)",
            sql: "CREATE ROLE r foo",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "UNENCRYPTED PASSWORD is refused in gram.y (0A000)",
            sql: "CREATE ROLE r UNENCRYPTED PASSWORD 'x'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "CURRENT_USER cannot name a new role (42939)",
            sql: "CREATE ROLE current_user",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "RENAME takes a RoleId, so not CURRENT_USER (42939)",
            sql: "ALTER ROLE current_user RENAME TO x",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "ALTER SYSTEM takes generic_set, which has no FROM CURRENT",
            sql: "ALTER SYSTEM SET x FROM CURRENT",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER GROUP names one role, not ALL",
            sql: "ALTER GROUP ALL ADD USER a",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER POLICY IF EXISTS only renames",
            sql: "ALTER POLICY IF EXISTS p ON t TO a",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a role option needs OPTION, TRUE or FALSE",
            sql: "GRANT r TO u WITH ADMIN",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a GRANT inside CREATE SCHEMA grants on objects only",
            sql: "CREATE SCHEMA s GRANT r TO u",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER DEFAULT PRIVILEGES takes no GRANTED BY",
            sql: "ALTER DEFAULT PRIVILEGES GRANT SELECT ON TABLES TO r GRANTED BY s",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a cursor is declared for a query, not for DML",
            sql: "DECLARE c CURSOR FOR INSERT INTO t VALUES (1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "EXPLAIN does not take CREATE VIEW",
            sql: "EXPLAIN CREATE VIEW v AS SELECT 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a direction keyword alone is the cursor's name",
            sql: "FETCH next",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a policy is PERMISSIVE or RESTRICTIVE, compared after folding (42601)",
            sql: "CREATE POLICY p ON t AS \"RESTRICTIVE\"",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "CREATE EXTENSION ... FROM is refused in gram.y (0A000)",
            sql: "CREATE EXTENSION e FROM x",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "CREATE SCHEMA IF NOT EXISTS takes no schema elements (0A000)",
            sql: "CREATE SCHEMA IF NOT EXISTS s CREATE TABLE t (a int)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "a schema element cannot be CREATE TABLE AS",
            sql: "CREATE SCHEMA s CREATE TABLE t AS SELECT 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a rule action cannot be MERGE",
            sql: "CREATE RULE r AS ON INSERT TO t DO (SELECT 1; MERGE INTO t USING s ON true WHEN MATCHED THEN DELETE)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a transform names FROM SQL and TO SQL at most once each",
            sql: "CREATE TRANSFORM FOR int LANGUAGE l (FROM SQL WITH FUNCTION f, FROM SQL WITH FUNCTION g)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "OR REPLACE is refused where gram.y has none",
            sql: "CREATE OR REPLACE CAST (int AS text) WITH INOUT",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a composite type's name has at most three parts, as makeRangeVarFromAnyName reads it",
            sql: "CREATE TYPE a.b.c.d AS (x int)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an enum type keeps any_name, so four parts are accepted",
            sql: "CREATE TYPE a.b.c.d AS ENUM ('x')",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a recursive view refuses WITH CHECK OPTION in gram.y (0A000)",
            sql: "CREATE RECURSIVE VIEW v (a) AS SELECT 1 WITH CHECK OPTION",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "CREATE ASSERTION parses, then is refused (0A000)",
            sql: "CREATE ASSERTION a CHECK (true)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "a CREATE that stops after a word no statement allows is refused",
            sql: "CREATE UNIQUE",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a trigger function argument cannot be an expression",
            sql: "CREATE TRIGGER g AFTER INSERT ON t EXECUTE FUNCTION f(1 + 1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a foreign table needs a SERVER",
            sql: "CREATE FOREIGN TABLE f (a int)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "COLLATE twice on one column is refused (42601)",
            sql: "CREATE TABLE t (a int COLLATE \"C\" COLLATE \"C\")",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a generated column must be GENERATED ALWAYS (42601)",
            sql: "CREATE TABLE t (a int GENERATED BY DEFAULT AS (1 + 2))",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a CHECK constraint marked DEFERRABLE parses, which PostgreSQL refuses only as an unsupported feature (0A000)",
            sql: "CREATE TABLE t (CHECK (a > 0) DEFERRABLE)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a UNIQUE constraint marked NOT VALID parses, which PostgreSQL refuses only as an unsupported feature (0A000)",
            sql: "CREATE TABLE t (UNIQUE (a) NOT VALID)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "NOT DEFERRABLE conflicts with INITIALLY DEFERRED (42601)",
            sql: "CREATE TABLE t (CONSTRAINT x PRIMARY KEY (a) NOT DEFERRABLE INITIALLY DEFERRED)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ON UPDATE takes no SET NULL column list (0A000)",
            sql: "CREATE TABLE t (a int REFERENCES p ON UPDATE SET NULL (a))",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "MATCH PARTIAL parses, which PostgreSQL refuses only as an unsupported feature (0A000)",
            sql: "CREATE TABLE t (a int REFERENCES p MATCH PARTIAL)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "an unknown partitioning strategy (22023)",
            sql: "CREATE TABLE t (a int) PARTITION BY foo (a)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "a partition key is a column, a call or a parenthesized expression",
            sql: "CREATE TABLE t (a int) PARTITION BY RANGE (1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a hash bound needs a remainder (42601)",
            sql: "CREATE TABLE t PARTITION OF p FOR VALUES WITH (MODULUS 4)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a hash bound names its modulus once (42710)",
            sql: "CREATE TABLE t PARTITION OF p FOR VALUES WITH (MODULUS 4, MODULUS 3, REMAINDER 1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "EXCLUDE and PERIOD as column names",
            sql: "CREATE TABLE t (exclude int, period int)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "IF as a table name",
            sql: "CREATE TABLE if (a int)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "CREATE TABLE AS EXECUTE with parameters",
            sql: "CREATE TABLE t AS EXECUTE q (1, 2) WITH DATA",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "CREATE TABLE AS takes column names, not definitions",
            sql: "CREATE TABLE t (a int) AS SELECT 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "LOCAL needs TEMP or TEMPORARY",
            sql: "CREATE LOCAL TABLE t (a int)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a table name has at most three parts (42601)",
            sql: "CREATE TABLE a.b.c.d (a int)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "SECURITY LABEL names no CAST, which only COMMENT names",
            sql: "SECURITY LABEL ON CAST (int AS text) IS 'x'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "SECURITY needs LABEL, its only statement",
            sql: "SECURITY ON TABLE t IS 'x'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an operator with one argument type needs NONE (42601 missing argument)",
            sql: "COMMENT ON OPERATOR + (int) IS 'x'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an operator has at most one NONE side",
            sql: "COMMENT ON OPERATOR + (NONE, NONE) IS 'x'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "CREATE needs an object kind",
            sql: "CREATE t1 ( ) LANGUAGE plpgsql",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an unknown table, which only analysis rejects",
            sql: "SELECT a, b FROM missing_t WHERE a > 1",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a keyword usable as a bare label",
            sql: "SELECT 1 like FROM t",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a generic type name before a string, as a typed literal",
            sql: "SELECT a 'x' FROM t",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a column-name keyword as a column",
            sql: "SELECT time FROM t",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a reserved keyword after AS",
            sql: "SELECT 1 AS from",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "IS NULL repeated",
            sql: "SELECT a IS NULL IS NULL",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "array types after :: and ARRAY with a bound",
            sql: "SELECT x::int[], '{1}'::int ARRAY[2]",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a join nested by its qualifiers",
            sql: "SELECT * FROM a JOIN b JOIN c ON true ON true",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a value function called with parentheses",
            sql: "SELECT current_schema()",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "WITH before a set operation with ORDER BY and LIMIT",
            sql: "WITH r AS MATERIALIZED (SELECT 1) SELECT * FROM r UNION SELECT 2 ORDER BY 1 LIMIT 1",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "INSERT with an alias, ON CONFLICT and RETURNING",
            sql: "INSERT INTO t AS x (a) VALUES (1) ON CONFLICT (a) DO UPDATE SET a = excluded.a RETURNING *",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "an ON CONFLICT target is a column, a windowless call or a parenthesized expression, never a literal",
            sql: "INSERT INTO t VALUES (1) ON CONFLICT (a, 'v') DO NOTHING",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an ON CONFLICT target's call and parenthesized expression",
            sql: "INSERT INTO t VALUES (1) ON CONFLICT (lower(a), (a + 1)) DO NOTHING",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "UPDATE with FROM",
            sql: "UPDATE t SET a = 1 FROM s WHERE t.id = s.id",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "DELETE with an alias and USING",
            sql: "DELETE FROM t u USING s WHERE u.id = s.id",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a semicolon inside a dollar quote",
            sql: "SELECT $$a;b$$; SELECT 2",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "OFFSET and FETCH in their standard spellings",
            sql: "SELECT 1 OFFSET 2 ROWS FETCH FIRST ROW ONLY",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "named arguments in both spellings",
            sql: "SELECT f(a => 1, b := 2)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "an aggregate with FILTER and a framed window",
            sql: "SELECT count(*) FILTER (WHERE x) OVER (PARTITION BY a ROWS BETWEEN 1 PRECEDING AND CURRENT ROW EXCLUDE TIES) FROM t",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "five dotted names as a field selection",
            sql: "SELECT a.b.c.d.e FROM t",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "ALTER TABLE ADD COLUMN, as a structured AlterObject",
            sql: "ALTER TABLE t ADD COLUMN a int",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "MERGE_ACTION(), as a keyword call",
            sql: "MERGE INTO t USING s ON true WHEN MATCHED THEN DELETE RETURNING merge_action()",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a comparison chained",
            sql: "SELECT a = b = c",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "LIKE chained",
            sql: "SELECT a like b like c",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a type-or-function keyword as a column",
            sql: "SELECT left FROM t",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a keyword that is not a bare label",
            sql: "SELECT 1 year",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a field of a call's result without parentheses",
            sql: "SELECT f(1).x",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a subscript on a constant",
            sql: "SELECT 'x'[1]",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ARRAY with empty brackets",
            sql: "SELECT CAST(NULL AS INT ARRAY [ ])",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "WITH TIES without ORDER BY",
            sql: "SELECT 1 FETCH FIRST ROWS WITH TIES",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "LIMIT with a comma",
            sql: "SELECT 1 LIMIT 1, 2",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a parenthesized table that is not a join",
            sql: "SELECT * FROM (t)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a statement starting with FROM",
            sql: "FROM ONLY t1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "AT TIME without ZONE",
            sql: "SELECT x at time",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a second ORDER BY around a parenthesized query",
            sql: "(SELECT 1 ORDER BY 1) ORDER BY 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a table name with four parts",
            sql: "SELECT 1 FROM a.b.c.d",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an unterminated string",
            sql: "SELECT 'abc",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "the UNIQUE predicate, refused as unsupported",
            sql: "SELECT UNIQUE (SELECT 1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "a malformed Unicode escape in an escape string",
            sql: "SELECT E'\\u12'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "COPY options in parentheses with a star argument",
            sql: "COPY t TO STDOUT WITH (FORMAT csv, FORCE_QUOTE *)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "old-style COPY options with a bare column list",
            sql: "COPY t (a, b) FROM STDIN WITH CSV HEADER FORCE NOT NULL a, b",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "COPY FROM PROGRAM with STDIN",
            sql: "COPY t FROM PROGRAM STDIN",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a number inside a COPY option's list",
            sql: "COPY t FROM 'f' (a (1))",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "COPY of a query FROM a file",
            sql: "COPY (SELECT 1) FROM STDIN",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "COPY TO with a WHERE clause",
            sql: "COPY t TO 'f' WHERE a > 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "USING without DELIMITERS in COPY",
            sql: "COPY t FROM 'f' USING ','",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "TRUNCATE of several relations with identity and drop behaviour",
            sql: "TRUNCATE TABLE ONLY a.b, c * RESTART IDENTITY CASCADE",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "CONTINUE without IDENTITY in TRUNCATE",
            sql: "TRUNCATE t CONTINUE",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a MERGE update when the source has no matching row",
            sql: "MERGE INTO t USING s ON true WHEN NOT MATCHED BY SOURCE THEN UPDATE SET a = 1",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a MERGE insert for a matched row",
            sql: "MERGE INTO t USING s ON true WHEN MATCHED THEN INSERT VALUES (1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a MERGE delete when the target has no matching row",
            sql: "MERGE INTO t USING s ON true WHEN NOT MATCHED BY TARGET THEN DELETE",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "SQL/JSON query options, each a clause of the keyword call",
            sql: "SELECT json_query(js, '$' RETURNING text WITH CONDITIONAL ARRAY WRAPPER KEEP QUOTES DEFAULT 1 ON EMPTY ERROR ON ERROR)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "ON ERROR before ON EMPTY in a SQL/JSON query",
            sql: "SELECT json_query(js, '$' ERROR ON ERROR EMPTY ON EMPTY)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an operator expression before VALUE in JSON_OBJECT",
            sql: "SELECT json_object(a || b VALUE 1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an unknown JSON encoding, refused as an invalid parameter",
            sql: "SELECT json_object('a': 1 FORMAT JSON ENCODING latin1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "a JSON_TABLE path that is not a string constant, refused as unsupported",
            sql: "SELECT * FROM json_table(js, 1 COLUMNS (a int)) jt",
            expected_verdict: ExpectedVerdict::Rejected { syntax: false },
        },
        VerdictTestCase {
            description: "a second DEFAULT on an XMLTABLE column",
            sql: "SELECT * FROM xmltable('/r' PASSING x COLUMNS a int DEFAULT 1 DEFAULT 2) t",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "XMLTABLE after LATERAL",
            sql: "SELECT * FROM LATERAL xmltable('/r' PASSING x COLUMNS a int) t",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "GROUP BY DISTINCT, held as the group's quantifier",
            sql: "SELECT a FROM t GROUP BY DISTINCT ROLLUP (a, b)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a row assigned across several UPDATE targets, split as PostgreSQL does",
            sql: "UPDATE t SET (a, b) = ROW(1, DEFAULT), c = 3",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a sub-SELECT assigned across several UPDATE targets, as one assignment",
            sql: "UPDATE t SET (a, b) = (SELECT 1, 2)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
    ];
    for test_case in test_cases {
        let verdict: ExpectedVerdict = parse(test_case.sql)
            .map(|parsed| ExpectedVerdict::Accepted {
                opaque: !parsed.gaps.is_empty(),
            })
            .unwrap_or_else(|error| ExpectedVerdict::Rejected {
                syntax: error.syntax,
            });
        assert_eq!(
            verdict, test_case.expected_verdict,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_sql_when_parsing_then_the_tree_follows_postgresqls_grammar() {
    let test_cases = [
        ShapeTestCase {
            description: "AND binds tighter than OR",
            sql: "SELECT a OR b AND c",
            pointer: "/0/select/expressions/0/or/right",
            expected_node: "and",
        },
        ShapeTestCase {
            description: "NOT binds looser than a comparison",
            sql: "SELECT NOT a = b",
            pointer: "/0/select/expressions/0/not/this",
            expected_node: "eq",
        },
        ShapeTestCase {
            description: "a cast binds tighter than unary minus",
            sql: "SELECT -x::int",
            pointer: "/0/select/expressions/0/neg/this",
            expected_node: "cast",
        },
        ShapeTestCase {
            description: "IS NULL applies to a whole comparison",
            sql: "SELECT a = b IS NULL",
            pointer: "/0/select/expressions/0/is_null/this",
            expected_node: "eq",
        },
        ShapeTestCase {
            description: "a keyword after an expression is its bare label",
            sql: "SELECT 1 like FROM t",
            pointer: "/0/select/expressions/0",
            expected_node: "alias",
        },
        ShapeTestCase {
            description: "a type name before a string is a typed literal",
            sql: "SELECT int4 '1'",
            pointer: "/0/select/expressions/0",
            expected_node: "cast",
        },
        ShapeTestCase {
            description: "the qualifier after a nested join belongs to the inner join",
            sql: "SELECT * FROM a JOIN b JOIN c ON true ON true",
            pointer: "/0/select/joins/0/this",
            expected_node: "joined_table",
        },
        ShapeTestCase {
            description: "a comma binds looser than JOIN, so the join stays with the item after the comma",
            sql: "SELECT * FROM a, b JOIN c ON true",
            pointer: "/0/select/from/expressions/1",
            expected_node: "joined_table",
        },
        ShapeTestCase {
            description: "INTERSECT binds tighter than UNION",
            sql: "SELECT 1 UNION SELECT 2 INTERSECT SELECT 3",
            pointer: "/0/union/right",
            expected_node: "intersect",
        },
        ShapeTestCase {
            description: "ORDER BY after a set operation belongs to the whole operation",
            sql: "SELECT 1 UNION SELECT 2 ORDER BY 1",
            pointer: "/0/union/order_by",
            expected_node: "expressions",
        },
        ShapeTestCase {
            description: "ON CONFLICT is kept on the insert",
            sql: "INSERT INTO t VALUES (1) ON CONFLICT DO NOTHING",
            pointer: "/0/insert/on_conflict",
            expected_node: "on_conflict",
        },
        ShapeTestCase {
            description: "COPY with a column list names the table and its columns",
            sql: "COPY t (a, b) FROM STDIN",
            pointer: "/0/copy/this",
            expected_node: "schema",
        },
        ShapeTestCase {
            description: "a MERGE source may be a joined table",
            sql: "MERGE INTO t USING a JOIN b ON true ON true WHEN MATCHED THEN DELETE",
            pointer: "/0/merge/using",
            expected_node: "joined_table",
        },
        ShapeTestCase {
            description: "SQLBuild's type marker is an annotation around its expression",
            sql: "SELECT __polyglot_typed(t.x, 'varchar(5)') AS v FROM t",
            pointer: "/0/select/expressions/0/alias/this/annotated",
            expected_node: "type_assertion",
        },
        ShapeTestCase {
            description: "SQLBuild's typed-like marker keeps the expression it is typed like",
            sql: "SELECT __polyglot_typed_like(x, y + 1) FROM t",
            pointer: "/0/select/expressions/0/annotated",
            expected_node: "type_like",
        },
        ShapeTestCase {
            description: "a type marker whose type text does not parse stays a call",
            sql: "SELECT __polyglot_typed(x, 'int garbage') FROM t",
            pointer: "/0/select/expressions/0",
            expected_node: "function",
        },
        ShapeTestCase {
            description: "TRUNCATE keeps every relation after the first",
            sql: "TRUNCATE a, b",
            pointer: "/0/truncate/extra_tables/0",
            expected_node: "table",
        },
    ];
    for test_case in test_cases {
        let parsed = parse(test_case.sql).expect(test_case.description);
        let tree: Value = serde_json::to_value(&parsed.statements).expect(test_case.description);
        let node: Option<&Value> = tree.pointer(test_case.pointer);
        assert!(
            node.and_then(Value::as_object)
                .is_some_and(|object| object.contains_key(test_case.expected_node)),
            "{}: {node:?}",
            test_case.description
        );
    }
}

#[test]
fn given_sql_when_parsing_then_nodes_record_their_source_range_in_characters() {
    let test_cases = [
        SpanTestCase {
            description: "a column after a multi-byte character counts characters, not bytes",
            sql: "SELECT 'é', bb FROM t",
            pointer: "/0/select/expressions/1/column/span",
            expected_span: [12, 14, 1, 15],
        },
        SpanTestCase {
            description: "a cast covers its qualified operand and type, on the second line",
            sql: "SELECT\n  t.\"Ab\"::int",
            pointer: "/0/select/expressions/0/cast/span",
            expected_span: [9, 20, 2, 14],
        },
        SpanTestCase {
            description: "a quoted name includes its quotes",
            sql: "SELECT\n  t.\"Ab\"::int",
            pointer: "/0/select/expressions/0/cast/this/column/name/span",
            expected_span: [11, 15, 2, 9],
        },
        SpanTestCase {
            description: "a query covers its WITH clause and ORDER BY",
            sql: "WITH c AS (SELECT 1) SELECT 2 ORDER BY 1",
            pointer: "/0/select/span",
            expected_span: [0, 40, 1, 41],
        },
        SpanTestCase {
            description: "a qualified star's qualifier covers every part of its name",
            sql: "SELECT s.\"T\".* FROM s.\"T\"",
            pointer: "/0/select/expressions/0/star/table/span",
            expected_span: [7, 12, 1, 13],
        },
    ];
    for test_case in test_cases {
        let parsed = parse(test_case.sql).expect(test_case.description);
        let tree: Value = serde_json::to_value(&parsed.statements).expect(test_case.description);
        let span: Option<[usize; 4]> = tree.pointer(test_case.pointer).map(|span| {
            ["start", "end", "line", "column"].map(|key| {
                span[key]
                    .as_u64()
                    .and_then(|value| usize::try_from(value).ok())
                    .unwrap_or(usize::MAX)
            })
        });
        assert_eq!(
            span,
            Some(test_case.expected_span),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_type_string_when_parsed_and_formatted_then_it_reads_as_postgresqls_format_type() {
    let test_cases = [
        TypeTextTestCase {
            description: "int",
            text: "int",
            expected_name: Ok("integer"),
        },
        TypeTextTestCase {
            description: "int8",
            text: "int8",
            expected_name: Ok("bigint"),
        },
        TypeTextTestCase {
            description: "float(24) is real",
            text: "float(24)",
            expected_name: Ok("real"),
        },
        TypeTextTestCase {
            description: "float(25) is double",
            text: "float(25)",
            expected_name: Ok("double precision"),
        },
        TypeTextTestCase {
            description: "float with no bits",
            text: "float(0)",
            expected_name: Err(false),
        },
        TypeTextTestCase {
            description: "float with too many bits",
            text: "float(54)",
            expected_name: Err(false),
        },
        TypeTextTestCase {
            description: "decimal with a precision only",
            text: "decimal(10)",
            expected_name: Ok("numeric(10,0)"),
        },
        TypeTextTestCase {
            description: "numeric with spaces",
            text: "numeric(18, 2)",
            expected_name: Ok("numeric(18,2)"),
        },
        TypeTextTestCase {
            description: "bare bit is one bit",
            text: "bit",
            expected_name: Ok("bit(1)"),
        },
        TypeTextTestCase {
            description: "varbit with a length",
            text: "varbit(5)",
            expected_name: Ok("bit varying(5)"),
        },
        TypeTextTestCase {
            description: "bare char is one character",
            text: "char",
            expected_name: Ok("character(1)"),
        },
        TypeTextTestCase {
            description: "bare bpchar has no length",
            text: "bpchar",
            expected_name: Ok("bpchar"),
        },
        TypeTextTestCase {
            description: "bpchar with a length",
            text: "bpchar(3)",
            expected_name: Ok("character(3)"),
        },
        TypeTextTestCase {
            description: "national char varying",
            text: "national char varying(4)",
            expected_name: Ok("character varying(4)"),
        },
        TypeTextTestCase {
            description: "upper-case varchar",
            text: "VARCHAR(19)",
            expected_name: Ok("character varying(19)"),
        },
        TypeTextTestCase {
            description: "time with precision",
            text: "time(3)",
            expected_name: Ok("time(3) without time zone"),
        },
        TypeTextTestCase {
            description: "timetz with precision",
            text: "timetz(3)",
            expected_name: Ok("time(3) with time zone"),
        },
        TypeTextTestCase {
            description: "timestamp precision is capped",
            text: "timestamp(8)",
            expected_name: Ok("timestamp(6) without time zone"),
        },
        TypeTextTestCase {
            description: "timestamptz",
            text: "timestamptz",
            expected_name: Ok("timestamp with time zone"),
        },
        TypeTextTestCase {
            description: "an interval range",
            text: "interval day to minute",
            expected_name: Ok("interval day to minute"),
        },
        TypeTextTestCase {
            description: "an interval range ending wrongly",
            text: "interval year to day",
            expected_name: Err(true),
        },
        TypeTextTestCase {
            description: "array bounds are dropped",
            text: "int[3][4]",
            expected_name: Ok("integer[]"),
        },
        TypeTextTestCase {
            description: "ARRAY spelling",
            text: "integer array[5]",
            expected_name: Ok("integer[]"),
        },
        TypeTextTestCase {
            description: "an array of sized varchar",
            text: "varchar(10)[]",
            expected_name: Ok("character varying(10)[]"),
        },
        TypeTextTestCase {
            description: "a catalogue-qualified sized name",
            text: "pg_catalog.varchar(5)",
            expected_name: Ok("character varying(5)"),
        },
        TypeTextTestCase {
            description: "a quoted catalogue name",
            text: "\"int4\"",
            expected_name: Ok("integer"),
        },
        TypeTextTestCase {
            description: "a quoted char is the one-byte type",
            text: "\"char\"",
            expected_name: Ok("\"char\""),
        },
        TypeTextTestCase {
            description: "a type the tree has no node for",
            text: "regclass",
            expected_name: Ok("regclass"),
        },
        TypeTextTestCase {
            description: "SETOF in a type string",
            text: "setof int",
            expected_name: Err(true),
        },
        TypeTextTestCase {
            description: "trailing words",
            text: "int garbage",
            expected_name: Err(true),
        },
        TypeTextTestCase {
            description: "an unclosed modifier list",
            text: "varchar(",
            expected_name: Err(true),
        },
    ];
    for test_case in test_cases {
        let name: Result<String, bool> = parse_type(test_case.text)
            .map(|data_type| format_type(&data_type).unwrap_or_default())
            .map_err(|error| error.syntax);
        assert_eq!(
            name.as_deref().map_err(|syntax| *syntax),
            test_case.expected_name,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_sql_when_parsing_strictly_then_any_parser_error_refuses_it() {
    let test_cases = [
        StrictTestCase {
            description: "a statement with comments after it",
            sql: "SELECT 1 /* c */ -- d",
            expected_outcome: Ok(1),
        },
        StrictTestCase {
            description: "only comments and semicolons",
            sql: " ; /* c */ ;",
            expected_outcome: Ok(0),
        },
        StrictTestCase {
            description: "a 42601 syntax error",
            sql: "SELECT 1 FROM",
            expected_outcome: Err(Some(true)),
        },
        StrictTestCase {
            description: "a 22023 error the grammar raises",
            sql: "SELECT 1::float(0)",
            expected_outcome: Err(Some(false)),
        },
        StrictTestCase {
            description: "an unterminated comment",
            sql: "SELECT 1 /* c",
            expected_outcome: Err(Some(true)),
        },
    ];
    for test_case in test_cases {
        let outcome: Result<usize, Option<bool>> = parse_strict(test_case.sql)
            .map(|parsed| parsed.statements.len())
            .map_err(|failure| failure.parse_error().map(|error| error.syntax));
        assert_eq!(
            outcome, test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_tokens_that_skip_a_byte_when_checking_coverage_then_strict_parsing_finds_it() {
    let test_cases = [
        GapTestCase {
            description: "every byte is in a token, a space or a comment",
            sql: "SELECT 1, /* c */ 2",
            ranges: &[(0, 6), (7, 8), (8, 9), (18, 19)],
            faulted: false,
            expected_gap: None,
        },
        GapTestCase {
            description: "a byte between tokens is in none",
            sql: "SELECT 1, /* c */ 2",
            ranges: &[(0, 6), (7, 8), (18, 19)],
            faulted: false,
            expected_gap: Some(8),
        },
        GapTestCase {
            description: "bytes after the last token are in none",
            sql: "SELECT 1, /* c */ 2",
            ranges: &[(0, 6), (7, 8), (8, 9)],
            faulted: false,
            expected_gap: Some(9),
        },
        GapTestCase {
            description: "bytes past a fault are the parser's to refuse",
            sql: "SELECT 1, /* c */ 2",
            ranges: &[(0, 6), (7, 8), (8, 9)],
            faulted: true,
            expected_gap: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            first_gap(test_case.sql, test_case.ranges, test_case.faulted),
            test_case.expected_gap,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_sql_when_parsing_for_conversion_then_the_tree_is_the_one_gram_y_makes() {
    let test_cases = [
        ValueTestCase {
            description: "the type name \"bit\" takes no length, unlike the keyword BIT",
            sql: "SELECT CAST('101' AS \"bit\")",
            pointer: "/0/select/expressions/0/cast/to",
            expected_json: "{\"data_type\":\"bit\",\"length\":null}",
        },
        ValueTestCase {
            description: "a bare name after TABLE continues the TABLE list, as preprocess_pubobj_list reads it",
            sql: "ALTER PUBLICATION p ADD TABLE a, b",
            pointer: "/0/alter_object/operands/1/tuple/expressions/0/var/this",
            expected_json: "\"TABLE\"",
        },
        ValueTestCase {
            description: "JSON_ARRAY of values without a null clause absents nulls, as gram.y defaults",
            sql: "SELECT JSON_ARRAY(1, 2)",
            pointer: "/0/select/expressions/0/keyword_call/options/0/var/this",
            expected_json: "\"ABSENT ON NULL\"",
        },
        ValueTestCase {
            description: "POSITION ( a IN b ) is position(b, a)",
            sql: "SELECT POSITION ( 'b' IN 'abc' )",
            pointer: "/0/select/expressions/0/function/args/0/literal/value",
            expected_json: "\"abc\"",
        },
        ValueTestCase {
            description: "OVERLAY ( a PLACING b FROM s FOR c ) is overlay(a, b, s, c)",
            sql: "SELECT OVERLAY ( 'abc' PLACING 'x' FROM 1 FOR 2 )",
            pointer: "/0/select/expressions/0/function/args/3/literal/value",
            expected_json: "\"2\"",
        },
        ValueTestCase {
            description: "SUBSTRING ( a FOR c ) starts at 1",
            sql: "SELECT SUBSTRING ( 'abc' FOR 2 )",
            pointer: "/0/select/expressions/0/function/args/1/literal/value",
            expected_json: "\"1\"",
        },
        ValueTestCase {
            description: "SUBSTRING ( a FOR c FROM s ) is substring(a, s, c)",
            sql: "SELECT SUBSTRING ( 'abc' FOR 2 FROM 3 )",
            pointer: "/0/select/expressions/0/function/args/1/literal/value",
            expected_json: "\"3\"",
        },
        ValueTestCase {
            description: "TRIM ( LEADING b FROM a ) is ltrim(a, b)",
            sql: "SELECT TRIM ( LEADING 'a' FROM 'abc' )",
            pointer: "/0/select/expressions/0/function/name",
            expected_json: "\"ltrim\"",
        },
        ValueTestCase {
            description: "TRIM ( TRAILING c FROM a , b ) puts c after the list",
            sql: "SELECT TRIM ( TRAILING 'a' FROM 'abc' , 'b' )",
            pointer: "/0/select/expressions/0/function/args/2/literal/value",
            expected_json: "\"a\"",
        },
        ValueTestCase {
            description: "TRIM ( a , b ) is btrim(a, b)",
            sql: "SELECT TRIM ( 'abc' , 'a' )",
            pointer: "/0/select/expressions/0/function/name",
            expected_json: "\"btrim\"",
        },
        ValueTestCase {
            description: "TRIM ( LEADING FROM a , b ) is ltrim(a, b)",
            sql: "SELECT TRIM ( LEADING FROM 'abc' , 'a' )",
            pointer: "/0/select/expressions/0/function/args/1/literal/value",
            expected_json: "\"a\"",
        },
    ];
    for test_case in test_cases {
        let parsed = parse(test_case.sql).expect(test_case.description);
        let tree: Value = serde_json::to_value(&parsed.statements).expect(test_case.description);
        assert_eq!(
            tree.pointer(test_case.pointer)
                .map(Value::to_string)
                .as_deref(),
            Some(test_case.expected_json),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_two_spellings_when_parsing_strictly_then_the_trees_differ_where_their_meanings_may() {
    let test_cases = [
        FoldTestCase {
            description: "N'x' is NCHAR 'x', as scan.l reads the N as the keyword NCHAR",
            written: "SELECT N'x'",
            other: "SELECT NCHAR 'x'",
            expected_same: true,
        },
        FoldTestCase {
            description: "N'x' is a character constant, not the untyped string 'x'",
            written: "SELECT N'x'",
            other: "SELECT 'x'",
            expected_same: false,
        },
        FoldTestCase {
            description: "a quoted ROW is a call of a function named ROW, which PostgreSQL refuses as an UPDATE source",
            written: "UPDATE t SET ( c1 , c2 ) = \"ROW\" ( 1 , 1 )",
            other: "UPDATE t SET ( c1 , c2 ) = ROW ( 1 , 1 )",
            expected_same: false,
        },
        FoldTestCase {
            description: "json_objectagg keeps a written WITHOUT UNIQUE",
            written: "SELECT json_objectagg ( k : v WITHOUT UNIQUE ) FROM t",
            other: "SELECT json_objectagg ( k : v ) FROM t",
            expected_same: false,
        },
        FoldTestCase {
            description: "json keeps a written WITHOUT UNIQUE KEYS",
            written: "SELECT json ( 'x' WITHOUT UNIQUE KEYS )",
            other: "SELECT json ( 'x' )",
            expected_same: false,
        },
        FoldTestCase {
            description: "json_object keeps a written WITHOUT UNIQUE",
            written: "SELECT json_object ( 'a' : 1 WITHOUT UNIQUE )",
            other: "SELECT json_object ( 'a' : 1 )",
            expected_same: false,
        },
        FoldTestCase {
            description: "json_object keeps WITHOUT UNIQUE after VALUE",
            written: "SELECT json_object ( 'a' VALUE 1 WITHOUT UNIQUE )",
            other: "SELECT json_object ( 'a' VALUE 1 )",
            expected_same: false,
        },
        FoldTestCase {
            description: "IS NOT JSON keeps a written WITHOUT UNIQUE",
            written: "SELECT 'x' IS NOT JSON VALUE WITHOUT UNIQUE",
            other: "SELECT 'x' IS NOT JSON VALUE",
            expected_same: false,
        },
        FoldTestCase {
            description: "json_array keeps a written ABSENT ON NULL",
            written: "SELECT json_array ( 1 ABSENT ON NULL )",
            other: "SELECT json_array ( 1 )",
            expected_same: false,
        },
        FoldTestCase {
            description: "json_arrayagg keeps a written ABSENT ON NULL",
            written: "SELECT json_arrayagg ( c1 ABSENT ON NULL ) FROM t",
            other: "SELECT json_arrayagg ( c1 ) FROM t",
            expected_same: false,
        },
        FoldTestCase {
            description: "SET NAMES keeps a written DEFAULT",
            written: "SET NAMES DEFAULT",
            other: "SET NAMES",
            expected_same: false,
        },
        FoldTestCase {
            description: "SESSION is SET's documented default scope",
            written: "SET SESSION NAMES 'UTF8'",
            other: "SET NAMES 'UTF8'",
            expected_same: true,
        },
        FoldTestCase {
            description: "SET ROLE = is the generic SET of role, not SET ROLE",
            written: "SET ROLE = NONE",
            other: "SET ROLE NONE",
            expected_same: false,
        },
        FoldTestCase {
            description: "a definition keeps a quoted 'true' apart from the keyword",
            written: "CREATE TYPE t ( INPUT = f , OUTPUT = g , COLLATABLE = 'true' )",
            other: "CREATE TYPE t ( INPUT = f , OUTPUT = g , COLLATABLE = true )",
            expected_same: false,
        },
        FoldTestCase {
            description: "a definition keeps OPERATOR ( ) as written",
            written: "CREATE OPERATOR + ( FUNCTION = f , COMMUTATOR = OPERATOR ( + ) )",
            other: "CREATE OPERATOR + ( FUNCTION = f , COMMUTATOR = + )",
            expected_same: false,
        },
        FoldTestCase {
            description: "DEC keeps its spelling",
            written: "SELECT 1 :: DEC",
            other: "SELECT 1 :: NUMERIC",
            expected_same: false,
        },
        FoldTestCase {
            description: "DEC keeps its spelling with a modifier that is no integer",
            written: "SELECT CAST ( NULL AS DEC ( 3 , v1 ) )",
            other: "SELECT CAST ( NULL AS NUMERIC ( 3 , v1 ) )",
            expected_same: false,
        },
        FoldTestCase {
            description: "NUMERIC and DECIMAL are one type",
            written: "SELECT 1 :: DECIMAL",
            other: "SELECT 1 :: NUMERIC",
            expected_same: true,
        },
        FoldTestCase {
            description: "an XMLTABLE column keeps a written NULL",
            written: "SELECT * FROM XMLTABLE ( '/r' PASSING x COLUMNS a INT PATH 'a' NULL )",
            other: "SELECT * FROM XMLTABLE ( '/r' PASSING x COLUMNS a INT PATH 'a' )",
            expected_same: false,
        },
        FoldTestCase {
            description: "a constraint trigger keeps a written DEFERRABLE",
            written: "CREATE CONSTRAINT TRIGGER g AFTER INSERT ON t DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION f ( )",
            other: "CREATE CONSTRAINT TRIGGER g AFTER INSERT ON t INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION f ( )",
            expected_same: false,
        },
        FoldTestCase {
            description: "INT is pg_catalog's, bare INT4 is found on the search path",
            written: "SELECT 1 :: INT",
            other: "SELECT 1 :: INT4",
            expected_same: false,
        },
        FoldTestCase {
            description: "BIGINT is not bare INT8",
            written: "SELECT 1 :: BIGINT",
            other: "SELECT 1 :: INT8",
            expected_same: false,
        },
        FoldTestCase {
            description: "BIT VARYING is not bare VARBIT",
            written: "SELECT 1 :: BIT VARYING",
            other: "SELECT 1 :: VARBIT",
            expected_same: false,
        },
        FoldTestCase {
            description: "BOOLEAN is not bare BOOL",
            written: "SELECT 1 :: BOOLEAN",
            other: "SELECT 1 :: BOOL",
            expected_same: false,
        },
        FoldTestCase {
            description: "FLOAT is not bare FLOAT8",
            written: "SELECT 1 :: FLOAT",
            other: "SELECT 1 :: FLOAT8",
            expected_same: false,
        },
        FoldTestCase {
            description: "REAL is not bare FLOAT4",
            written: "SELECT 1 :: REAL",
            other: "SELECT 1 :: FLOAT4",
            expected_same: false,
        },
        FoldTestCase {
            description: "SMALLINT is not bare INT2",
            written: "SELECT 1 :: SMALLINT",
            other: "SELECT 1 :: INT2",
            expected_same: false,
        },
        FoldTestCase {
            description: "TIME WITH TIME ZONE is not bare TIMETZ",
            written: "SELECT 1 :: TIME WITH TIME ZONE",
            other: "SELECT 1 :: TIMETZ",
            expected_same: false,
        },
        FoldTestCase {
            description: "TIMESTAMP WITH TIME ZONE is not bare TIMESTAMPTZ",
            written: "SELECT 1 :: TIMESTAMP WITH TIME ZONE",
            other: "SELECT 1 :: TIMESTAMPTZ",
            expected_same: false,
        },
        FoldTestCase {
            description: "CHAR and CHARACTER are one type",
            written: "SELECT 1 :: CHAR ( 2 )",
            other: "SELECT 1 :: CHARACTER ( 2 )",
            expected_same: true,
        },
        FoldTestCase {
            description: "VARCHAR and CHARACTER VARYING are one type",
            written: "SELECT 1 :: VARCHAR",
            other: "SELECT 1 :: CHARACTER VARYING",
            expected_same: true,
        },
        FoldTestCase {
            description: "DOUBLE PRECISION and FLOAT are one type",
            written: "SELECT 1 :: DOUBLE PRECISION",
            other: "SELECT 1 :: FLOAT",
            expected_same: true,
        },
        FoldTestCase {
            description: "a publication keeps each written TABLE",
            written: "CREATE PUBLICATION p FOR TABLE t1 , TABLE t1",
            other: "CREATE PUBLICATION p FOR TABLE t1 , t1",
            expected_same: false,
        },
        FoldTestCase {
            description: "ALTER PUBLICATION keeps each written TABLE",
            written: "ALTER PUBLICATION p ADD TABLE t1 , TABLE t2",
            other: "ALTER PUBLICATION p ADD TABLE t1 , t2",
            expected_same: false,
        },
        FoldTestCase {
            description: "pre-7.3 COPY keeps a written WITH",
            written: "COPY t FROM STDIN WITH NULL AS 'm'",
            other: "COPY t FROM STDIN NULL AS 'm'",
            expected_same: false,
        },
        FoldTestCase {
            description: "pre-7.3 COPY keeps a written AS",
            written: "COPY t TO STDOUT WITH NULL AS 'm'",
            other: "COPY t TO STDOUT WITH NULL 'm'",
            expected_same: false,
        },
        FoldTestCase {
            description: "IS JSON keeps a written VALUE, which no page calls the default",
            written: "SELECT ( 1 IS JSON VALUE )",
            other: "SELECT ( 1 IS JSON )",
            expected_same: false,
        },
        FoldTestCase {
            description: "GROUP BY keeps a written ALL",
            written: "SELECT c1 FROM t GROUP BY ALL c1",
            other: "SELECT c1 FROM t GROUP BY c1",
            expected_same: false,
        },
        FoldTestCase {
            description: "a quoted partition strategy is the strategy, compared without case",
            written: "CREATE TABLE t ( a INT ) PARTITION BY \"RANGE\" ( a )",
            other: "CREATE TABLE t ( a INT ) PARTITION BY RANGE ( a )",
            expected_same: true,
        },
    ];
    for test_case in test_cases {
        let written_tree: Value = written(
            serde_json::to_value(
                parse_strict(test_case.written)
                    .expect(test_case.written)
                    .statements,
            )
            .expect("JSON"),
        );
        let other_tree: Value = written(
            serde_json::to_value(
                parse_strict(test_case.other)
                    .expect(test_case.other)
                    .statements,
            )
            .expect("JSON"),
        );
        assert_eq!(
            written_tree == other_tree,
            test_case.expected_same,
            "{}",
            test_case.description
        );
    }
}

//! PostgreSQL 18.6's refusals that need no schema: receipts refused, neighbours it accepts.

use crate::postgres::profile::tests::helpers::{postgres_rule_codes, postgres_rule_findings};
use crate::postgres::profile::tests::test_types::{RefusalTestCase, RuleMessageTestCase};

#[test]
fn given_a_statement_postgres_18_6_refuses_without_a_schema_when_checking_then_its_rule_is_found() {
    let test_cases = [
        RefusalTestCase {
            description: "receipt: no language specified",
            sql: "CREATE FUNCTION t1 ( ) COST 1",
            expected_code: Some("E250"),
        },
        RefusalTestCase {
            description: "receipt: function result type must be specified",
            sql: "CREATE FUNCTION t1 ( ) RETURN 1",
            expected_code: Some("E251"),
        },
        RefusalTestCase {
            description: "receipt: WITH query name \"w1\" specified more than once",
            sql: "WITH RECURSIVE w1 AS ( SELECT 1 ) , w1 AS ( SELECT 1 ) DELETE FROM t1 * AS a1 USING t1 , t1 WHERE TRUE RETURNING WITH ( OLD AS o1 , NEW AS o1 ) * , 1",
            expected_code: Some("E252"),
        },
        RefusalTestCase {
            description: "receipt: no function body specified",
            sql: "CREATE PROCEDURE t1 ( ) LANGUAGE plpgsql",
            expected_code: Some("E253"),
        },
        RefusalTestCase {
            description: "receipt: subquery has too few columns",
            sql: "SELECT ( ROW ( 1 , 2 ) < ( SELECT * FROM ( SELECT 1 ) ) )",
            expected_code: Some("E254"),
        },
        RefusalTestCase {
            description: "receipt: parameter name \"a1\" used more than once",
            sql: "CREATE OR REPLACE PROCEDURE t1 ( IN a1 INT DEFAULT 1 , IN a1 INT DEFAULT 1 ) LANGUAGE plpgsql",
            expected_code: Some("E255"),
        },
        RefusalTestCase {
            description: "receipt: ORDER BY position 1 is not in select list",
            sql: "SELECT ORDER BY 1 USING <",
            expected_code: Some("E256"),
        },
        RefusalTestCase {
            description: "receipt: missing FROM-clause entry for table \"v1\"",
            sql: "SELECT ( v1 . v1 . v1 )",
            expected_code: Some("E257"),
        },
        RefusalTestCase {
            description: "receipt: SELECT * with no tables specified is not valid",
            sql: "SELECT *",
            expected_code: Some("E258"),
        },
        RefusalTestCase {
            description: "receipt: ON COMMIT can only be used on temporary tables",
            sql: "CREATE TABLE t1 ( ) ON COMMIT DROP",
            expected_code: Some("E259"),
        },
        RefusalTestCase {
            description: "receipt: relation \"t1\" in FOR UPDATE clause not found in FROM clause",
            sql: "SELECT FOR UPDATE OF t1",
            expected_code: Some("E260"),
        },
        RefusalTestCase {
            description: "receipt: source data type and target data type are the same",
            sql: "CREATE CAST ( INT AS INT ) WITH INOUT",
            expected_code: Some("E261"),
        },
        RefusalTestCase {
            description: "receipt: operator argument types must be specified",
            sql: "CREATE OPERATOR + ( FUNCTION = f1 )",
            expected_code: Some("E262"),
        },
        RefusalTestCase {
            description: "receipt: op ANY/ALL (array) requires array on right side",
            sql: "SELECT ( 1 < ALL ( 1 ) )",
            expected_code: Some("E263"),
        },
        RefusalTestCase {
            description: "receipt: argument name \"v1\" used more than once",
            sql: "SELECT ( f1 ( v1 := 1 , v1 := 1 ) )",
            expected_code: Some("E264"),
        },
        RefusalTestCase {
            description: "receipt: cannot use non-string types with WITH UNIQUE KEYS clause",
            sql: "SELECT JSON ( 1 WITH UNIQUE )",
            expected_code: Some("E265"),
        },
        RefusalTestCase {
            description: "receipt: cannot use non-string types with explicit FORMAT JSON clause",
            sql: "SELECT JSON_OBJECT ( 1 VALUE 1 FORMAT JSON )",
            expected_code: Some("E266"),
        },
        RefusalTestCase {
            description: "receipt: WITH query \"t1\" has 1 columns available but 2 columns specified",
            sql: "CREATE OR REPLACE TEMP RECURSIVE VIEW t1 ( c1 , c1 ) WITH ( v1 = 1 , v1 = 1 ) AS SELECT 1",
            expected_code: Some("E268"),
        },
        RefusalTestCase {
            description: "receipt: cannot use type integer in IS JSON predicate",
            sql: "SELECT ( 1 IS JSON )",
            expected_code: Some("E269"),
        },
        RefusalTestCase {
            description: "receipt: collations are not supported by type integer",
            sql: "SELECT ( 1 COLLATE v1 )",
            expected_code: Some("E270"),
        },
        RefusalTestCase {
            description: "receipt: unrecognized VACUUM option \"v1\"",
            sql: "VACUUM ( v1 )",
            expected_code: Some("E271"),
        },
        RefusalTestCase {
            description: "receipt: cannot use constant expression as partition key",
            sql: "CREATE TABLE t1 ( ) PARTITION BY RANGE ( ( 1 ) )",
            expected_code: Some("E272"),
        },
        RefusalTestCase {
            description: "receipt: column \"v1\" specified more than once",
            sql: "CREATE TYPE t1 AS ( v1 INT COLLATE v1 , v1 INT )",
            expected_code: Some("E273"),
        },
        RefusalTestCase {
            description: "receipt: VALUES lists must all be the same length",
            sql: "VALUES ( 1 , 1 ) , ( 1 ) ORDER BY 1 ASC , 1 LIMIT 1 OFFSET 1 ROW",
            expected_code: Some("E275"),
        },
        RefusalTestCase {
            description: "receipt: window \"w1\" is already defined",
            sql: "SELECT WINDOW w1 AS ( ) , w1 AS ( )",
            expected_code: Some("E276"),
        },
        RefusalTestCase {
            description: "receipt: duplicate JSON_TABLE column or path name: c1",
            sql: "SELECT * FROM JSON_TABLE ( v1 , '$' AS v1 PASSING 1 AS v1 , 1 AS v1 COLUMNS ( c1 INT , c1 INT ) ERROR ON ERROR )",
            expected_code: Some("E277"),
        },
        RefusalTestCase {
            description: "receipt: cannot determine type of empty array",
            sql: "SELECT ( ARRAY [ ] )",
            expected_code: Some("E278"),
        },
        RefusalTestCase {
            description: "receipt: MERGE_ACTION() can only be used in the RETURNING list of a MERGE command",
            sql: "SELECT MERGE_ACTION ( )",
            expected_code: Some("E279"),
        },
        RefusalTestCase {
            description: "receipt: unnamed XML attribute value must be a column reference",
            sql: "SELECT XMLELEMENT ( NAME t1 , XMLATTRIBUTES ( 1 ) )",
            expected_code: Some("E280"),
        },
        RefusalTestCase {
            description: "receipt: GROUP BY position 1 is not in select list",
            sql: "SELECT INTO t2 GROUP BY 1",
            expected_code: Some("E281"),
        },
        RefusalTestCase {
            description: "receipt: cannot cast type unknown to anyenum",
            sql: "SELECT CAST ( NULL AS ANYENUM )",
            expected_code: Some("E282"),
        },
        RefusalTestCase {
            description: "receipt: aggregate msfunc must be specified when mstype is specified",
            sql: "CREATE AGGREGATE t1 ( INT ) ( SFUNC = v1 , STYPE = INT , MSTYPE = 'INT' )",
            expected_code: Some("E284"),
        },
        RefusalTestCase {
            description: "receipt: only boolean operators can merge join",
            sql: "ALTER OPERATOR + ( INT , INT ) SET ( MERGES )",
            expected_code: Some("E285"),
        },
        RefusalTestCase {
            description: "receipt: parameter \"lc_collate\" must be specified",
            sql: "CREATE COLLATION t1 ( RULES = v1 )",
            expected_code: Some("E286"),
        },
        RefusalTestCase {
            description: "receipt: is_template requires a Boolean value",
            sql: "CREATE DATABASE t1 IS_TEMPLATE v1",
            expected_code: Some("E287"),
        },
        RefusalTestCase {
            description: "a one-column assignment from a parenthesized value (run on PostgreSQL 18.6 with t1)",
            sql: "UPDATE t1 SET ( c1 ) = ( 1 )",
            expected_code: Some("E283"),
        },
        RefusalTestCase {
            description: "SELECT * with no tables counts no width for GROUP BY",
            sql: "SELECT * GROUP BY 1",
            expected_code: Some("E258"),
        },
        RefusalTestCase {
            description: "SELECT * with no tables in a rule action",
            sql: "CREATE RULE r9 AS ON UPDATE TO t1 DO ALSO SELECT *",
            expected_code: Some("E258"),
        },
        RefusalTestCase {
            description: "an unknown option after the publication names",
            sql: "ALTER SUBSCRIPTION t9 SET PUBLICATION p1 WITH ( nope = 1 )",
            expected_code: Some("E271"),
        },
        RefusalTestCase {
            description: "a three-part column's name repeats a column's",
            sql: "SELECT XMLELEMENT ( NAME x , XMLATTRIBUTES ( public . t1 . c1 , c1 ) ) FROM t1",
            expected_code: Some("E280"),
        },
        RefusalTestCase {
            description: "a field of a parenthesised row is no column reference",
            sql: "SELECT XMLELEMENT ( NAME x , XMLATTRIBUTES ( ( t1 ) . c1 ) ) FROM t1",
            expected_code: Some("E280"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            postgres_rule_codes(test_case.sql),
            test_case.expected_code.into_iter().collect::<Vec<_>>(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_neighbour_postgres_18_6_accepts_when_checking_then_no_rule_is_found() {
    let test_cases = [
        RefusalTestCase {
            description: "a polymorphic argument of a quoted SQL body",
            sql: "CREATE FUNCTION f9 ( x anyelement ) RETURNS INT LANGUAGE sql AS 'SELECT 1'",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a RETURN body implies LANGUAGE sql",
            sql: "CREATE FUNCTION t1 ( ) RETURNS INT RETURN 1",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a BEGIN ATOMIC procedure implies LANGUAGE sql",
            sql: "CREATE PROCEDURE t1 ( ) BEGIN ATOMIC SELECT 1 ; END",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an OUT parameter gives the result type",
            sql: "CREATE FUNCTION t1 ( OUT a INT ) LANGUAGE sql AS 'select 1'",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an INOUT parameter gives the result type",
            sql: "CREATE FUNCTION t1 ( INOUT a INT ) LANGUAGE sql AS 'select 1'",
            expected_code: None,
        },
        RefusalTestCase {
            description: "RETURNS TABLE gives the result type",
            sql: "CREATE FUNCTION t1 ( ) RETURNS TABLE ( a INT ) LANGUAGE sql AS 'select 1'",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a procedure needs no result type",
            sql: "CREATE PROCEDURE t1 ( a INT ) LANGUAGE sql AS 'select 1'",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a nested WITH may reuse an outer name",
            sql: "WITH w1 AS ( SELECT 1 ) INSERT INTO t1 ( c1 ) SELECT * FROM ( WITH w1 AS ( SELECT 2 ) SELECT * FROM w1 ) s",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a star over a stored table has no known width",
            sql: "SELECT ( ROW ( 1 , 2 ) IN ( SELECT * FROM t1 ) )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a row of two against two columns",
            sql: "SELECT ( ROW ( 1 , 2 ) = ANY ( SELECT * FROM ( SELECT 1 , 2 ) s ) )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an input may share a name with an output",
            sql: "CREATE FUNCTION t1 ( a INT , OUT a INT ) LANGUAGE sql AS 'select 1'",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an input may share a name with a RETURNS TABLE column",
            sql: "CREATE FUNCTION t1 ( a INT ) RETURNS TABLE ( a INT ) LANGUAGE sql AS 'select 1'",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an ORDER BY position with USING in the select list",
            sql: "SELECT 1 ORDER BY 1 USING <",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a qualified star with its table in FROM",
            sql: "SELECT ROW ( t1 . * ) FROM t1",
            expected_code: None,
        },
        RefusalTestCase {
            description: "* with a FROM",
            sql: "SELECT * FROM t1",
            expected_code: None,
        },
        RefusalTestCase {
            description: "ON COMMIT on a temporary table",
            sql: "CREATE TEMP TABLE t9 ( ) ON COMMIT DROP",
            expected_code: None,
        },
        RefusalTestCase {
            description: "ON COMMIT on a table in pg_temp",
            sql: "CREATE TABLE pg_temp . t9 ( ) ON COMMIT DROP",
            expected_code: None,
        },
        RefusalTestCase {
            description: "FOR UPDATE OF an alias in FROM",
            sql: "SELECT 1 FROM t1 AS a FOR UPDATE OF a",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a length-coercion cast to the same type",
            sql: "CREATE CAST ( INT AS INT ) WITH FUNCTION int4pl ( INT , INT )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an operator with both argument types",
            sql: "CREATE OPERATOR ### ( FUNCTION = int4pl , LEFTARG = INT , RIGHTARG = INT )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "ANY over an array",
            sql: "SELECT ( 1 < ANY ( ARRAY [ 1 ] ) )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "ANY over an untyped string read as an array",
            sql: "SELECT ( 1 = ANY ( '{1}' ) )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "two argument names",
            sql: "SELECT MAKE_INTERVAL ( days => 1 , hours => 2 )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "WITH UNIQUE on an untyped string",
            sql: "SELECT JSON ( '{}' WITH UNIQUE )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "WITH UNIQUE on bytea",
            sql: "SELECT JSON ( BYTEA '\\x7b7d' WITH UNIQUE )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "FORMAT JSON on a string",
            sql: "SELECT JSON_ARRAY ( '1' FORMAT JSON )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "ENCODING on bytea",
            sql: "SELECT JSON_ARRAY ( BYTEA '\\x31' FORMAT JSON ENCODING UTF8 )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a view naming fewer columns",
            sql: "CREATE VIEW t9 ( c1 ) AS SELECT 1 , 2",
            expected_code: None,
        },
        RefusalTestCase {
            description: "IS JSON on text",
            sql: "SELECT ( '1' IS JSON )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "COLLATE on text",
            sql: "SELECT ( 'a' COLLATE \"C\" )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "VACUUM's own options",
            sql: "VACUUM ( VERBOSE , SKIP_LOCKED )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "ANALYZE's own options",
            sql: "ANALYZE ( VERBOSE ) t1",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a column partition key",
            sql: "CREATE TABLE t9 ( c INT ) PARTITION BY RANGE ( c )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a composite type of two attributes",
            sql: "CREATE TYPE t9 AS ( v1 INT , \"V1\" INT )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "VALUES rows of one length",
            sql: "VALUES ( 1 , 1 ) , ( 2 , 2 )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "two windows",
            sql: "SELECT 1 WINDOW w1 AS ( ) , w2 AS ( )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "JSON_TABLE columns of different names",
            sql: "SELECT * FROM JSON_TABLE ( JSONB '1' , '$' COLUMNS ( c1 INT , c2 INT ) )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an empty array cast to an array type",
            sql: "SELECT ( ARRAY [ ] ) :: INT [ ]",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a nested empty array under a cast",
            sql: "SELECT ARRAY [ ARRAY [ ] ] :: INT [ ]",
            expected_code: None,
        },
        RefusalTestCase {
            description: "MERGE_ACTION in MERGE RETURNING",
            sql: "MERGE INTO t1 USING t2 ON TRUE WHEN MATCHED THEN DELETE RETURNING MERGE_ACTION ( )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "XML attributes of different names",
            sql: "SELECT XMLELEMENT ( NAME t1 , XMLATTRIBUTES ( c1 , 2 AS v1 ) ) FROM t1",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a GROUP BY position in the select list",
            sql: "SELECT 1 GROUP BY 1",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a string cast to cstring",
            sql: "SELECT 'x' :: cstring",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a one-column assignment from ROW",
            sql: "UPDATE t1 SET ( c1 ) = ROW ( 1 )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a one-column assignment from a sub-select",
            sql: "UPDATE t1 SET ( c1 ) = ( SELECT 1 )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a libc collation with a locale",
            sql: "CREATE COLLATION t9 ( LOCALE = 'C' )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a collation copied from another",
            sql: "CREATE COLLATION t9 FROM \"C\"",
            expected_code: None,
        },
        RefusalTestCase {
            description: "IS_TEMPLATE set to on",
            sql: "CREATE DATABASE t9 IS_TEMPLATE on",
            expected_code: None,
        },
        RefusalTestCase {
            description: "IS_TEMPLATE set to 01, the integer 1",
            sql: "CREATE DATABASE t9 IS_TEMPLATE 01",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a comma join of two derived tables counts both",
            sql: "SELECT ( ROW ( 1 , 2 ) IN ( SELECT * FROM ( SELECT 1 ) a , ( SELECT 2 ) b ) )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "publication names before WITH are no options",
            sql: "ALTER SUBSCRIPTION t9 SET PUBLICATION p1 , p2 WITH ( refresh = false )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an added publication name is no option",
            sql: "ALTER SUBSCRIPTION t9 ADD PUBLICATION p3 WITH ( refresh = false )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a dropped publication name is no option",
            sql: "ALTER SUBSCRIPTION t9 DROP PUBLICATION p1 WITH ( refresh = false )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a cast types a parenthesised inner ARRAY[]",
            sql: "SELECT ARRAY [ ( ARRAY [ ] ) ] :: INT [ ]",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a one-column assignment from a parenthesised ROW",
            sql: "UPDATE t1 SET ( c1 ) = ( ROW ( 1 ) )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a parenthesised column is a column reference",
            sql: "SELECT XMLELEMENT ( NAME x , XMLATTRIBUTES ( ( c1 ) ) ) FROM t1",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a quoted collation provider",
            sql: "CREATE COLLATION t9 ( provider = \"icu\" , locale = 'und' )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a star over a USING join merges the shared column",
            sql: "SELECT ( ROW ( 1 , 2 , 3 ) IN ( SELECT * FROM ( SELECT 1 a , 2 b ) x JOIN ( SELECT 1 a , 3 c ) y USING ( a ) ) )",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a three-part column is a column reference",
            sql: "SELECT XMLELEMENT ( NAME x , XMLATTRIBUTES ( public . t1 . c1 ) ) FROM t1",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a table's star is a column reference",
            sql: "SELECT XMLELEMENT ( NAME x , XMLATTRIBUTES ( t1 . * ) ) FROM t1",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an output named by a call the profile does not model, AT TIME ZONE, opens its sub-select (18.6: accepted, named timezone)",
            sql: "SELECT timezone FROM (SELECT ts AT TIME ZONE 'UTC' FROM (SELECT now() AS ts) a) s",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a prefix operator, which PostgreSQL names ?column? (18.6: accepted)",
            sql: "SELECT \"?column?\" FROM (SELECT @ a FROM (SELECT -1 AS a) x) s",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an unknown column of a sub-select whose operator output PostgreSQL names ?column? (18.6: 42703)",
            sql: "SELECT nope FROM (SELECT @ a FROM (SELECT -1 AS a) x) s",
            expected_code: Some("E201"),
        },
        RefusalTestCase {
            description: "a record expansion (x).*, whose columns open its sub-select (18.6: accepted)",
            sql: "SELECT a FROM (SELECT (x).* FROM (SELECT 1 AS a, 2 AS b) x) s",
            expected_code: None,
        },
        RefusalTestCase {
            description: "the column SEARCH ... SET adds to a recursive CTE (18.6: accepted)",
            sql: "WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM r WHERE n < 3) SEARCH DEPTH FIRST BY n SET ord SELECT ord FROM r",
            expected_code: None,
        },
        RefusalTestCase {
            description: "the columns CYCLE ... SET ... USING adds to a recursive CTE (18.6: accepted)",
            sql: "WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM r WHERE n < 3) CYCLE n SET is_cycle USING path SELECT is_cycle, path FROM r",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an unmodeled output under a cast, which keeps its own name (18.6: accepted, named timezone)",
            sql: "SELECT timezone FROM (SELECT (now() AT TIME ZONE 'UTC')::text) s",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an unmodeled output as CASE's ELSE, which names the CASE (18.6: accepted, named timezone)",
            sql: "SELECT timezone FROM (SELECT CASE WHEN true THEN null ELSE now() AT TIME ZONE 'UTC' END) s",
            expected_code: None,
        },
        RefusalTestCase {
            description: "an unmodeled output of a scalar sub-select, which names it (18.6: accepted, named timezone)",
            sql: "SELECT timezone FROM (SELECT (SELECT now() AT TIME ZONE 'UTC')) s",
            expected_code: None,
        },
        RefusalTestCase {
            description: "a recursive CTE reading itself, not the outer CTE of its name (18.6: accepted)",
            sql: "WITH c AS (SELECT 1 a) SELECT * FROM (WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<3) SELECT * FROM c) s",
            expected_code: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            postgres_rule_codes(test_case.sql),
            test_case.expected_code.into_iter().collect::<Vec<_>>(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_statement_postgres_18_6_refuses_when_checking_then_the_message_gives_its_reason() {
    let test_cases: [RuleMessageTestCase; 14] = [
        RuleMessageTestCase {
            description: "pg18: partition key column 2 has pseudo-type unknown",
            sql: "CREATE TABLE t9 ( a int ) PARTITION BY HASH ( a , ( 'x' ) )",
            expected_findings: &[("E272", "Partition key column 2 has the pseudo-type unknown")],
        },
        RuleMessageTestCase {
            description: "pg18: the first constant key decides, here cannot use constant expression as partition key",
            sql: "CREATE TABLE t9 ( a int ) PARTITION BY RANGE ( ( 1 ) , ( 'x' ) )",
            expected_findings: &[("E272", "A constant expression cannot be a partition key")],
        },
        RuleMessageTestCase {
            description: "pg18: NULL is unknown, so partition key column 1 has pseudo-type unknown",
            sql: "CREATE TABLE t9 ( a int ) PARTITION BY RANGE ( ( NULL ) )",
            expected_findings: &[("E272", "Partition key column 1 has the pseudo-type unknown")],
        },
        RuleMessageTestCase {
            description: "pg18: SQL function with unquoted function body cannot have polymorphic arguments, reported alone",
            sql: "CREATE FUNCTION f9 ( x anyenum ) RETURNS anyenum LANGUAGE sql RETURN NULL :: anyenum",
            expected_findings: &[(
                "E282",
                "An SQL function with an unquoted body cannot have polymorphic arguments",
            )],
        },
        RuleMessageTestCase {
            description: "pg18: cannot cast type unknown to anyenum",
            sql: "SELECT NULL :: anyenum",
            expected_findings: &[(
                "E282",
                "Type unknown cannot be cast to the pseudo-type anyenum",
            )],
        },
        RuleMessageTestCase {
            description: "pg18: N'x' is a character constant, so cannot use constant expression as partition key",
            sql: "CREATE TABLE t9 ( a int ) PARTITION BY RANGE ( ( N'x' ) )",
            expected_findings: &[("E272", "A constant expression cannot be a partition key")],
        },
        RuleMessageTestCase {
            description: "pg18: polymorphic arguments, here pg_catalog.anyelement",
            sql: "CREATE FUNCTION f9 ( x pg_catalog.anyelement ) RETURNS int LANGUAGE sql RETURN 1",
            expected_findings: &[(
                "E282",
                "An SQL function with an unquoted body cannot have polymorphic arguments",
            )],
        },
        RuleMessageTestCase {
            description: "pg18: polymorphic arguments, here \"pg_catalog\".\"anyelement\"",
            sql: "CREATE FUNCTION f9 ( x \"pg_catalog\".\"anyelement\" ) RETURNS int LANGUAGE sql RETURN 1",
            expected_findings: &[(
                "E282",
                "An SQL function with an unquoted body cannot have polymorphic arguments",
            )],
        },
        RuleMessageTestCase {
            description: "pg18: polymorphic arguments, here \"anyelement\"",
            sql: "CREATE FUNCTION f9 ( x \"anyelement\" ) RETURNS int LANGUAGE sql RETURN 1",
            expected_findings: &[(
                "E282",
                "An SQL function with an unquoted body cannot have polymorphic arguments",
            )],
        },
        RuleMessageTestCase {
            description: "pg18: type AnyElement does not exist, a quoted name keeping its case",
            sql: "CREATE FUNCTION f9 ( x \"AnyElement\" ) RETURNS int LANGUAGE sql RETURN 1",
            expected_findings: &[],
        },
        RuleMessageTestCase {
            description: "pg18: type public.anyelement does not exist, a pseudo-type being only in pg_catalog",
            sql: "CREATE FUNCTION f9 ( x public.anyelement ) RETURNS int LANGUAGE sql RETURN 1",
            expected_findings: &[],
        },
        RuleMessageTestCase {
            description: "pg18: GROUP BY position 2 is not in select list, inside ROLLUP",
            sql: "SELECT 1 GROUP BY ROLLUP ( 2 )",
            expected_findings: &[("E281", "GROUP BY position is not in the select list")],
        },
        RuleMessageTestCase {
            description: "pg18: GROUP BY position 2 is not in select list, in a list inside CUBE inside GROUPING SETS",
            sql: "SELECT 1 GROUP BY GROUPING SETS ( CUBE ( 1 , ( 2 , 1 ) ) )",
            expected_findings: &[("E281", "GROUP BY position is not in the select list")],
        },
        RuleMessageTestCase {
            description: "pg18: a ROW inside ROLLUP is one key, no position",
            sql: "SELECT 1 GROUP BY ROLLUP ( ROW ( 1 , 2 ) )",
            expected_findings: &[],
        },
    ];
    for test_case in test_cases {
        let found: Vec<(&str, String)> = postgres_rule_findings(test_case.sql);
        let found: Vec<(&str, &str)> = found
            .iter()
            .map(|(code, message)| (*code, message.as_str()))
            .collect();
        assert_eq!(
            found, test_case.expected_findings,
            "{}",
            test_case.description
        );
    }
}

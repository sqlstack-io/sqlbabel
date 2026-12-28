//! Verdicts and trees of the ClickHouse parser, each verdict confirmed against ClickHouse 26.1.

use serde_json::Value;

use crate::parse::main::parse::parse;
use crate::parse::main::parse_strict::parse_strict;
use crate::parse::tests::test_types::{
    DepthTestCase, ExpectedVerdict, SMALL_STACK, SpellingTestCase, ValueTestCase, VerdictTestCase,
};

#[test]
fn given_sql_when_parsing_then_the_verdict_is_clickhouses() {
    let test_cases = [
        VerdictTestCase {
            description: "NOT IDENTIFIED accepts an immediate expiry on creation and alteration",
            sql: "CREATE USER u NOT IDENTIFIED VALID UNTIL '2027-01-01'; ALTER USER u NOT IDENTIFIED VALID UNTIL '2027-02-01'",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a method expiry needs a value",
            sql: "CREATE USER u NOT IDENTIFIED VALID UNTIL",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a method cannot have two expiries",
            sql: "ALTER USER u NOT IDENTIFIED VALID UNTIL '2027-01-01' VALID UNTIL '2028-01-01'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "HOST separates the method from its expiry",
            sql: "CREATE USER u NOT IDENTIFIED HOST LOCAL VALID UNTIL '2027-01-01'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "FORMAT requires data before a statement terminator",
            sql: "INSERT INTO t FORMAT CSV;",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "utility output allows settings on either side of the format",
            sql: "SHOW TABLES INTO OUTFILE 'out' SETTINGS max_threads=1 FORMAT JSON; CHECK TABLE t FORMAT JSON SETTINGS max_threads=1",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a transaction needs the second keyword",
            sql: "BEGIN",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a transaction ends without a second keyword",
            sql: "COMMIT TRANSACTION",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a numeric setting cannot use boolean shorthand",
            sql: "SET max_threads",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a query parameter requires a value",
            sql: "SET param_x",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "default roles separate excluded roles from recipients",
            sql: "SET DEFAULT ROLE ALL EXCEPT editor, admin TO CURRENT_USER, analyst",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a default role requires a recipient",
            sql: "SET DEFAULT ROLE NONE TO",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "CHECK GRANT takes a privilege list before the target",
            sql: "CHECK GRANT SELECT(id), INSERT ON analytics.orders",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a source privilege names a supported source",
            sql: "GRANT READ ON S3 TO example_reader",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a table name cannot stand in for a source",
            sql: "GRANT READ ON v1 TO example_reader",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a role grant cannot use a privilege option",
            sql: "GRANT editor TO analyst WITH GRANT OPTION",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a profile can combine constraints, inheritance and recipients",
            sql: "CREATE SETTINGS PROFILE p SETTINGS max_threads = 2 MIN 1 MAX = 4 CONST INHERIT base TO ALL EXCEPT u1, u2",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a comma can continue a setting list or introduce a new action",
            sql: "ALTER ROLE r DROP SETTINGS x, y, ADD PROFILES a, b, MODIFY SETTINGS max_threads MAX 3",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a role setting needs a value or constraint",
            sql: "CREATE ROLE r SETTINGS max_threads",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a comma-separated DROP must precede additions",
            sql: "ALTER ROLE r ADD SETTINGS max_threads = 1, DROP ALL SETTINGS",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a second argument list cannot be empty",
            sql: "SELECT quantile(0.5)()",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "the first list may be empty with or without a second list",
            sql: "SELECT count(), quantile()(1)",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a frame keyword needs a bound",
            sql: "SELECT dense_rank() OVER (ROWS)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a quoted frame keyword can name a parent window",
            sql: r#"SELECT sum(x) OVER ("ROWS")"#,
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a column name alone does not specify a type",
            sql: "CREATE TABLE t (Dynamic) ENGINE = Memory",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a default supplies the type when no type was written",
            sql: "CREATE TABLE t (c DEFAULT 1, d Dynamic) ENGINE = Memory",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a partial hex escape is a syntax error",
            sql: r"SELECT '\x1'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a byte outside UTF-8 cannot be represented by a text literal",
            sql: r"SELECT '\x80'",
            expected_verdict: ExpectedVerdict::Accepted {
                gap: Some("non_utf8_literal"),
            },
        },
        VerdictTestCase {
            description: "a trailing WITH ROLLUP is a grouping modifier",
            sql: "SELECT a FROM t GROUP BY a WITH ROLLUP",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "the ternary operator is accepted",
            sql: "SELECT a ? b : c FROM t",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a lambda body cannot itself be a bare lambda",
            sql: "SELECT x -> x -> 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a lambda over a parameter tuple is a function argument",
            sql: "SELECT arrayMap((x, y) -> x + y, a, b) FROM t",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a parenthesised VALUES list is not a table source",
            sql: "SELECT * FROM (VALUES (1, 2))",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an at sign does not start an expression",
            sql: "SELECT @'relation' AS r",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "LIKE takes no ESCAPE clause",
            sql: "SELECT x LIKE 'a' ESCAPE 'b' FROM t",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a backslash escapes a quote, so this string never closes",
            sql: "SELECT 'a' LIKE '\\_%' ESCAPE '\\'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an interval string must name known units",
            sql: "SELECT INTERVAL '1 fortnight'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an interval string may hold several units",
            sql: "SELECT INTERVAL '1 day 2 hour'",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a keyword is a valid alias after AS",
            sql: "SELECT 1 AS from FROM t",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "FINAL and SAMPLE ... OFFSET follow a table",
            sql: "SELECT * FROM t FINAL SAMPLE 1/10 OFFSET 1/2",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a parametric aggregate takes its parameters first",
            sql: "SELECT quantiles(0.5, 0.9)(x) FROM t",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a cast type may be a string, and :: takes a nested type",
            sql: "SELECT CAST(1, 'Nullable(Int8)'), 1::Array(Nullable(Int8))",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "PREWHERE comes before WHERE, and QUALIFY after it",
            sql: "SELECT 1 FROM t AS t2 PREWHERE a WHERE b QUALIFY c",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "FORMAT and SETTINGS may close a query in either order",
            sql: "SELECT 1 FORMAT JSON SETTINGS max_threads = 1; SELECT 1 SETTINGS max_threads = 1 FORMAT JSON",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a MergeTree table with column codecs, keys, TTL and settings",
            sql: "CREATE TABLE t (a Nullable(Int64), b String DEFAULT 'x' COMMENT 'c', c LowCardinality(String) CODEC(ZSTD(1))) ENGINE = ReplacingMergeTree(v) PARTITION BY toYYYYMM(d) ORDER BY (a, b) TTL d + INTERVAL 1 DAY SETTINGS index_granularity = 8192",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a lambda function definition with a nullable cast",
            sql: "CREATE OR REPLACE FUNCTION f AS (x) -> CAST((x) AS Nullable(Float64))",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "attach a table from a directory with its schema and storage",
            sql: "ATTACH TABLE test FROM '01188_attach/test' (s String, n UInt8) ENGINE = File(TSV)",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a partition id may be supplied as a parameter",
            sql: "UPDATE t SET x=2 IN PARTITION ID {p:String} WHERE y=1",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "partition values may be tuples or literals",
            sql: "ALTER TABLE t DROP PARTITION (1, 'a'), DROP PARTITION (-2)",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a partition value cannot be a bare column",
            sql: "DELETE FROM t IN PARTITION p1 WHERE x=1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a partition value cannot be an arithmetic expression",
            sql: "UPDATE t SET x=2 IN PARTITION 1+2 WHERE y=1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a partition value is not a partition key definition",
            sql: "ALTER TABLE t DROP PARTITION toYYYYMM(d)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "partition actions are a list",
            sql: "ALTER TABLE t DROP PARTITION ID '1', DROP PARTITION ID '2'",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "EXCHANGE TABLES, KILL QUERY and DROP ... SYNC",
            sql: "EXCHANGE TABLES a AND b; KILL QUERY WHERE query_id IN ('x') ASYNC; DROP TABLE IF EXISTS a.b SYNC",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "DROP POLICY allows several singleton pairs",
            sql: "DROP POLICY p1 ON t1, p2 ON t2, p3 ON t3",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "CLUSTER as a policy target or cluster clause",
            sql: "DROP POLICY p ON t, q ON cluster; DROP POLICY p ON t, q ON cluster.t2; DROP POLICY p ON t, t2 ON CLUSTER default",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "MOVE may target every table in a database",
            sql: "MOVE ROW POLICY p ON db.* TO local_directory; MOVE ROW POLICY p ON * TO local_directory",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "MOVE cannot apply a policy across databases",
            sql: "MOVE ROW POLICY p ON *.* TO local_directory",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a shared table ends the policy list",
            sql: "DROP ROW POLICY p1, p2 ON t1, p3 ON t3",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a later policy cannot take several tables",
            sql: "DROP POLICY p1 ON t1, p2 ON t2, t3",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a shared policy ends the table list",
            sql: "DROP ROW POLICY p1 ON t1, db.t2, p3 ON t3",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a second ON group cannot share its table",
            sql: "DROP ROW POLICY p1 ON t1, p2, p3 ON t3",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "INSERT may end at its FORMAT, the data following outside the query",
            sql: "INSERT INTO t FORMAT CSV",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a lightweight DELETE takes SETTINGS",
            sql: "DELETE FROM t WHERE x IN (1) SETTINGS transform_null_in = 1",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a qualified USING column is accepted",
            sql: "SELECT * FROM a JOIN b USING (a.k)",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a USING expression is accepted, but the shared tree has no place for it",
            sql: "SELECT * FROM a JOIN b USING (k + 1)",
            expected_verdict: ExpectedVerdict::Accepted {
                gap: Some("using_expression"),
            },
        },
        VerdictTestCase {
            description: "a LIMIT after LIMIT BY has independent bounds",
            sql: "SELECT a FROM t ORDER BY a LIMIT 1 BY a LIMIT 5",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a query parameter is kept with its type",
            sql: "SELECT {p:String}",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "an Identifier parameter stands for a name, which the shared tree lacks",
            sql: "SELECT {c:Identifier} FROM t",
            expected_verdict: ExpectedVerdict::Accepted {
                gap: Some("identifier_parameter"),
            },
        },
        VerdictTestCase {
            description: "= ANY takes a subquery",
            sql: "SELECT 1 = ANY (SELECT 1)",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "inf is a number, so brackets after it are no call",
            sql: "SELECT inf(1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "[] after a dotted name reads a JSON array subcolumn",
            sql: "SELECT c1.a.b[].c, c1.a[][].b FROM t1",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "[] needs a dotted name before it",
            sql: "SELECT c1[] FROM t1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "[] does not follow brackets",
            sql: "SELECT (c1.a)[].b FROM t1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ANY with no subquery after = is a call",
            sql: "SELECT 1 = ANY (1)",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "== ALL takes a doubly bracketed subquery",
            sql: "SELECT 1 == ALL ((SELECT 1))",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "<=> has no ANY form",
            sql: "SELECT 1 <=> ANY (SELECT 1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "AS needs a name after it",
            sql: "SELECT 1 AS",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "GLOBAL and ANY qualify the same join",
            sql: "SELECT a, b FROM t GLOBAL ANY LEFT JOIN u USING a",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "the log list is optional",
            sql: "SYSTEM FLUSH LOGS",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "SHOW TABLE allows the CREATE keyword to be omitted",
            sql: "SHOW TABLE analytics.orders",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "SHOW COLUMNS cannot qualify a table twice",
            sql: "SHOW COLUMNS FROM analytics.orders IN reports",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a sync source list needs a replica after the comma",
            sql: "SYSTEM SYNC REPLICA db.t LIGHTWEIGHT FROM 'r1',",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a singular view action needs a name",
            sql: "SYSTEM START VIEW",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a ternary may not be followed by another ternary or OR without brackets",
            sql: "SELECT a ? 1 : 0 ? 1 : 2",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "OR after a ternary's else operand is refused",
            sql: "SELECT a ? 1 : 0 OR b",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a bracketed ternary may be a condition, and AND binds into the else operand",
            sql: "SELECT (a ? 1 : 0) ? 1 : 2, a ? 1 : 0 AND b, b OR a ? 1 : 0",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "one trailing semicolon, then only a comment",
            sql: "SELECT 1; -- c",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "an empty statement between semicolons is an empty query",
            sql: "SELECT 1; /* c */ ; SELECT 2",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a leading semicolon is an empty query",
            sql: ";SELECT 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a comment alone is an empty query",
            sql: "-- only a comment",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a query cannot stop after SELECT",
            sql: "SELECT",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "TRUNCATE's TABLE keyword is optional",
            sql: "TRUNCATE analytics.orders",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "TRUNCATE keeps IF EXISTS, ON CLUSTER and SYNC",
            sql: "TRUNCATE TABLE IF EXISTS orders ON CLUSTER main SYNC",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "TRUNCATE takes one table",
            sql: "TRUNCATE TABLE orders, customers",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "TRUNCATE takes no CASCADE",
            sql: "TRUNCATE TABLE orders CASCADE",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a table name has at most two parts",
            sql: "TRUNCATE TABLE a.b.c",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "an ALTER command starts with a keyword",
            sql: "ALTER TABLE a.b.c DELETE WHERE 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "TRUNCATE DATABASE has a database target",
            sql: "TRUNCATE DATABASE analytics",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "TRUNCATE ... NO DELAY is a gap",
            sql: "TRUNCATE TABLE orders NO DELAY",
            expected_verdict: ExpectedVerdict::Accepted {
                gap: Some("truncate_no_delay"),
            },
        },
        VerdictTestCase {
            description: "SETTINGS after a TRUNCATE is a gap",
            sql: "TRUNCATE TABLE orders SETTINGS a = 1",
            expected_verdict: ExpectedVerdict::Accepted {
                gap: Some("statement_output"),
            },
        },
        VerdictTestCase {
            description: "OPTIMIZE takes FINAL, DEDUPLICATE and CLEANUP in that order",
            sql: "OPTIMIZE TABLE orders PARTITION ID '202401' FINAL DEDUPLICATE CLEANUP",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "OPTIMIZE needs TABLE",
            sql: "OPTIMIZE orders FINAL",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "OPTIMIZE takes FINAL or FORCE, not both",
            sql: "OPTIMIZE TABLE orders FINAL FORCE",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "OPTIMIZE takes DEDUPLICATE after FINAL",
            sql: "OPTIMIZE TABLE orders DEDUPLICATE FINAL",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "DEDUPLICATE BY allows an exclusion",
            sql: "OPTIMIZE TABLE orders DEDUPLICATE BY * EXCEPT ts",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "DEDUPLICATE BY cannot transform the selected columns",
            sql: "OPTIMIZE TABLE orders DEDUPLICATE BY * APPLY(sum)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a temporary table can be created from a query",
            sql: "CREATE OR REPLACE TEMPORARY TABLE scratch ENGINE = Memory AS SELECT * FROM orders",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "CREATE TEMPORARY needs TABLE or VIEW",
            sql: "CREATE TEMPORARY scratch AS SELECT 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "temporary views and temporary tables have different replacement rules",
            sql: "CREATE TEMPORARY VIEW scratch AS SELECT 1",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a materialized view may name a UUID and typed destination columns",
            sql: "CREATE MATERIALIZED VIEW v UUID '00000000-0000-0000-0000-000000000001' TO t (a UInt64) AS SELECT 1 AS a",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "window view event time clauses accept equals signs",
            sql: "CREATE WINDOW VIEW test.wv TO test.dst WATERMARK=ASCENDING ALLOWED_LATENESS=INTERVAL '2' SECOND AS SELECT count(a) AS count, tumbleEnd(wid) AS w_end FROM test.mt GROUP BY tumble(timestamp, INTERVAL '5' SECOND) AS wid",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "window views admit typed columns and EMPTY",
            sql: "CREATE WINDOW VIEW wv (c UInt8) EMPTY AS SELECT 1 AS c",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "window view column declarations require types",
            sql: "CREATE WINDOW VIEW wv (c) AS SELECT 1 AS c",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "column settings require parentheses",
            sql: "CREATE TABLE t (x UInt64 SETTINGS max_compress_block_size = 1024) ENGINE = Memory",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a substitution name cannot be quoted",
            sql: r#"SELECT {"name":Int32}"#,
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a wildcard cannot take the table name as an alias",
            sql: "SELECT * orders WHERE id = 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a refresh interval can have an offset and dependencies",
            sql: "CREATE MATERIALIZED VIEW v REFRESH EVERY 1 HOUR OFFSET 1 MINUTE DEPENDS ON orders APPEND TO totals EMPTY AS SELECT 1",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "a relative refresh cannot have an offset",
            sql: "ALTER TABLE v MODIFY REFRESH AFTER 1 HOUR OFFSET 1 MINUTE",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "replacement and conditional creation conflict",
            sql: "CREATE OR REPLACE VIEW IF NOT EXISTS v AS SELECT 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER ... DELETE takes a subquery in its predicate",
            sql: "ALTER TABLE orders DELETE WHERE id IN (SELECT id FROM analytics.customers)",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "ALTER ... DELETE needs WHERE",
            sql: "ALTER TABLE orders DELETE",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a mutation predicate takes no alias, even in brackets",
            sql: "ALTER TABLE orders DELETE WHERE (1 AS x)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER ... DELETE can restrict a partition",
            sql: "ALTER TABLE orders DELETE IN PARTITION 202401 WHERE id = 1",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "only a partition can move to a table",
            sql: "ALTER TABLE orders MOVE PART 'all_1_1_0' TO TABLE archive",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER ... UPDATE assigns several columns, with subqueries",
            sql: "ALTER TABLE orders UPDATE a = 1, b = (SELECT 2) WHERE c IN (SELECT d FROM e)",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "ALTER ... UPDATE needs WHERE",
            sql: "ALTER TABLE orders UPDATE status = 'x'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "ALTER ... UPDATE assigns to a bare column name",
            sql: "ALTER TABLE orders UPDATE o.status = 'x' WHERE 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "SETTINGS after an ALTER is a gap",
            sql: "ALTER TABLE orders DELETE WHERE id = 1 SETTINGS mutations_sync = 2",
            expected_verdict: ExpectedVerdict::Accepted {
                gap: Some("statement_output"),
            },
        },
        VerdictTestCase {
            description: "INTO OUTFILE takes APPEND, TRUNCATE, AND STDOUT and COMPRESSION in that order",
            sql: "SELECT * FROM orders INTO OUTFILE 'x.csv.gz' APPEND TRUNCATE AND STDOUT COMPRESSION 'gzip' LEVEL -1 FORMAT CSV",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "INTO OUTFILE takes AND STDOUT after APPEND",
            sql: "SELECT * FROM orders INTO OUTFILE 'x.csv' AND STDOUT APPEND",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "INTO OUTFILE takes a string",
            sql: "SELECT * FROM orders INTO OUTFILE x",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "INTO OUTFILE comes before FORMAT",
            sql: "SELECT * FROM orders FORMAT CSV INTO OUTFILE 'x.csv'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a compression level is a number",
            sql: "SELECT * FROM orders INTO OUTFILE 'x.csv' COMPRESSION 'gzip' LEVEL 'a'",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "INTO OUTFILE after a set operation is a gap",
            sql: "SELECT 1 UNION ALL SELECT 2 INTO OUTFILE 'x.csv'",
            expected_verdict: ExpectedVerdict::Accepted {
                gap: Some("into_outfile"),
            },
        },
        VerdictTestCase {
            description: "a table in FROM has at most two parts",
            sql: "SELECT * FROM a.b.c",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a joined table has at most two parts",
            sql: "SELECT * FROM t JOIN a.b.c ON 1",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a table function may have a three-part name",
            sql: "SELECT * FROM a.b.c(1)",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "an ARRAY JOIN expression may have three parts",
            sql: "SELECT * FROM t ARRAY JOIN a.b.c",
            expected_verdict: ExpectedVerdict::Accepted { gap: None },
        },
        VerdictTestCase {
            description: "DESCRIBE takes a table of at most two parts",
            sql: "DESCRIBE a.b.c",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "INSERT takes a table of at most two parts",
            sql: "INSERT INTO a.b.c VALUES (1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "DROP takes a table of at most two parts",
            sql: "DROP TABLE a.b.c",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
    ];
    for test_case in test_cases {
        let verdict: ExpectedVerdict = parse(test_case.sql)
            .map(|parsed| ExpectedVerdict::Accepted {
                gap: parsed.gaps.first().map(|gap| gap.construct),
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
fn given_format_data_when_parsing_then_the_payload_stays_in_one_statement() {
    let test_cases = [
        ValueTestCase {
            description: "FORMAT data preserves a line comment",
            sql: "INSERT INTO t FORMAT CSV\r\n--hello",
            pointer: "/0/insert/query/function/args/1/literal/value",
            expected_json: "\"--hello\"",
        },
        ValueTestCase {
            description: "FORMAT data preserves a block comment",
            sql: "INSERT INTO t FORMAT CSV\r\n/*abc*/",
            pointer: "/0/insert/query/function/args/1/literal/value",
            expected_json: "\"/*abc*/\"",
        },
        ValueTestCase {
            description: "FORMAT data preserves a statement separator",
            sql: "INSERT INTO t FORMAT CSV\r\n;SELECT 42",
            pointer: "/0/insert/query/function/args/1/literal/value",
            expected_json: "\";SELECT 42\"",
        },
        ValueTestCase {
            description: "FORMAT data preserves an escape sequence",
            sql: "INSERT INTO t FORMAT CSV\r\n'\\x'",
            pointer: "/0/insert/query/function/args/1/literal/value",
            expected_json: "\"'\\\\x'\"",
        },
        ValueTestCase {
            description: "FORMAT data preserves leading spaces",
            sql: "INSERT INTO t FORMAT CSV\r\n  two spaces",
            pointer: "/0/insert/query/function/args/1/literal/value",
            expected_json: "\"  two spaces\"",
        },
        ValueTestCase {
            description: "FORMAT data preserves a leading newline",
            sql: "INSERT INTO t FORMAT CSV\r\n\nrow",
            pointer: "/0/insert/query/function/args/1/literal/value",
            expected_json: "\"\\nrow\"",
        },
    ];
    for test_case in test_cases {
        let parsed = parse_strict(test_case.sql).expect(test_case.description);
        assert_eq!(parsed.statements.len(), 1, "{}", test_case.description);
        assert!(parsed.gaps.is_empty(), "{}", test_case.description);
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
fn given_sql_when_parsing_then_the_tree_keeps_what_clickhouse_parsed() {
    let test_cases = [
        ValueTestCase {
            description: "DATABASE alone is a database name",
            sql: "USE DATABASE",
            pointer: "/0/use/this/name",
            expected_json: r#""DATABASE""#,
        },
        ValueTestCase {
            description: "the second setting uses boolean shorthand",
            sql: "SET max_threads = 2, force_index_by_date",
            pointer: "/0/set_statement/items/1/no_equals",
            expected_json: "true",
        },
        ValueTestCase {
            description: "hex bytes form UTF-8 characters while escaped backslashes stay literal",
            sql: r"SELECT 'a/\xC3\xA9\xF0\x9F\x90\x8B\\x1'",
            pointer: "/0/select/expressions/0/literal/value",
            expected_json: r#""a/é🐋\\x1""#,
        },
        ValueTestCase {
            description: "GROUPING SETS keeps each set, the empty one as an empty tuple",
            sql: "SELECT a FROM t GROUP BY GROUPING SETS ((a), ())",
            pointer: "/0/select/group_by/expressions/0/grouping_sets/expressions/1/tuple/expressions",
            expected_json: "[]",
        },
        ValueTestCase {
            description: "CUBE keeps its keys in order",
            sql: "SELECT a FROM t GROUP BY CUBE(a, b)",
            pointer: "/0/select/group_by/expressions/0/cube/expressions/1/column/name/name",
            expected_json: "\"b\"",
        },
        ValueTestCase {
            description: "* binds tighter than +",
            sql: "SELECT 1 + 2 * 3",
            pointer: "/0/select/expressions/0/add/right/mul/right/literal/value",
            expected_json: "\"3\"",
        },
        ValueTestCase {
            description: "NOT binds looser than =",
            sql: "SELECT NOT a = b",
            pointer: "/0/select/expressions/0/not/this/eq/right/column/name/name",
            expected_json: "\"b\"",
        },
        ValueTestCase {
            description: "the ternary operator is an IF node, apart from an if call",
            sql: "SELECT a ? b : c",
            pointer: "/0/select/expressions/0/if_func/false_value/column/name/name",
            expected_json: "\"c\"",
        },
        ValueTestCase {
            description: "a heredoc keeps its tag",
            sql: "SELECT $h$a 'b'$h$",
            pointer: "/0/select/expressions/0/heredoc/tag/var/this",
            expected_json: "\"h\"",
        },
        ValueTestCase {
            description: "a heredoc keeps its text as a string",
            sql: "SELECT $h$a 'b'$h$",
            pointer: "/0/select/expressions/0/heredoc/this/literal/value",
            expected_json: "\"a 'b'\"",
        },
        ValueTestCase {
            description: "a heredoc without a tag has none",
            sql: "SELECT $$a$$",
            pointer: "/0/select/expressions/0/heredoc/tag",
            expected_json: "null",
        },
        ValueTestCase {
            description: "t.N is the tupleElement call written with a dot",
            sql: "SELECT t.1 FROM x",
            pointer: "/0/select/expressions/0/function/written_as",
            expected_json: "\".\"",
        },
        ValueTestCase {
            description: "t.N keeps the call's name and index",
            sql: "SELECT t.1 FROM x",
            pointer: "/0/select/expressions/0/function/args/1/literal/value",
            expected_json: "\"1\"",
        },
        ValueTestCase {
            description: "== records its spelling",
            sql: "SELECT a == b",
            pointer: "/0/select/expressions/0/eq/written_as",
            expected_json: "\"==\"",
        },
        ValueTestCase {
            description: "!= records its spelling",
            sql: "SELECT a != b",
            pointer: "/0/select/expressions/0/neq/written_as",
            expected_json: "\"!=\"",
        },
        ValueTestCase {
            description: "IS NOT DISTINCT FROM records its spelling, apart from <=>",
            sql: "SELECT a IS NOT DISTINCT FROM b",
            pointer: "/0/select/expressions/0/null_safe_eq/written_as",
            expected_json: "\"IS NOT DISTINCT FROM\"",
        },
        ValueTestCase {
            description: "a keyword alias after AS keeps its name",
            sql: "SELECT 1 AS from FROM t",
            pointer: "/0/select/expressions/0/alias/alias/name",
            expected_json: "\"from\"",
        },
        ValueTestCase {
            description: "FINAL is kept on its table",
            sql: "SELECT * FROM t FINAL",
            pointer: "/0/select/from/expressions/0/table/final_",
            expected_json: "true",
        },
        ValueTestCase {
            description: "a parametric aggregate keeps its parameters apart from its arguments",
            sql: "SELECT quantiles(0.5)(x) FROM t",
            pointer: "/0/select/expressions/0/parameterized_agg/params/0/literal/value",
            expected_json: "\"0.5\"",
        },
        ValueTestCase {
            description: "a bare inf is a number even where a column has its name",
            sql: "SELECT inf FROM (SELECT 1 AS inf)",
            pointer: "/0/select/expressions/0/literal/value",
            expected_json: "\"inf\"",
        },
        ValueTestCase {
            description: "Infinity and NaN keep their spelling",
            sql: "SELECT Infinity, NaN",
            pointer: "/0/select/expressions/1/literal/value",
            expected_json: "\"NaN\"",
        },
        ValueTestCase {
            description: "a quoted inf is a column",
            sql: "SELECT `inf` FROM t",
            pointer: "/0/select/expressions/0/column/name/name",
            expected_json: "\"inf\"",
        },
        ValueTestCase {
            description: "a query parameter is a Brace parameter",
            sql: "SELECT {p1: UInt32}",
            pointer: "/0/select/expressions/0/parameter/style",
            expected_json: "\"Brace\"",
        },
        ValueTestCase {
            description: "a query parameter keeps its type",
            sql: "SELECT {p1: UInt32}",
            pointer: "/0/select/expressions/0/parameter/data_type/clickhouse_type/name",
            expected_json: "\"UInt32\"",
        },
        ValueTestCase {
            description: "a nested query parameter type keeps its structure",
            sql: "SELECT {p: Array(Nullable(String))}",
            pointer: "/0/select/expressions/0/parameter/data_type/element_type/inner/clickhouse_type/name",
            expected_json: "\"String\"",
        },
        ValueTestCase {
            description: "!= ALL keeps its operator",
            sql: "SELECT 1 != ALL (SELECT 1)",
            pointer: "/0/select/expressions/0/all/op",
            expected_json: "\"Neq\"",
        },
        ValueTestCase {
            description: "= ANY keeps its query",
            sql: "SELECT 1 = any (SELECT 2)",
            pointer: "/0/select/expressions/0/any/subquery/select/expressions/0/literal/value",
            expected_json: "\"2\"",
        },
        ValueTestCase {
            description: "any without a subquery after = is the function",
            sql: "SELECT 1 = any(x) FROM t",
            pointer: "/0/select/expressions/0/eq/right/function/name",
            expected_json: "\"any\"",
        },
        ValueTestCase {
            description: "ANY then ALL is ALL, as ClickHouse's parser falls back to it",
            sql: "SELECT 1 = ANY ALL (SELECT 1)",
            pointer: "/0/select/expressions/0/all/op",
            expected_json: "\"Eq\"",
        },
        ValueTestCase {
            description: "EXTRACT with FROM names its date part",
            sql: "SELECT EXTRACT(DAY FROM d) FROM t",
            pointer: "/0/select/expressions/0/extract/field",
            expected_json: "\"Day\"",
        },
        ValueTestCase {
            description: "EXTRACT keeps a unit spelling with no standard part as written",
            sql: "SELECT EXTRACT(SQL_TSI_DAY FROM d) FROM t",
            pointer: "/0/select/expressions/0/extract/field/Custom",
            expected_json: "\"SQL_TSI_DAY\"",
        },
        ValueTestCase {
            description: "extract with a comma is the regex function",
            sql: "SELECT extract('ab', 'a')",
            pointer: "/0/select/expressions/0/function/name",
            expected_json: "\"extract\"",
        },
        ValueTestCase {
            description: "a comparison binds before the quantified node is used",
            sql: "SELECT 1 + 1 >= ALL (SELECT 1)",
            pointer: "/0/select/expressions/0/all/this/add/left/literal/value",
            expected_json: "\"1\"",
        },
        ValueTestCase {
            description: "a :: cast keeps its nested type",
            sql: "SELECT 1::Array(Nullable(Int8))",
            pointer: "/0/select/expressions/0/cast/to/element_type/inner/clickhouse_type/name",
            expected_json: "\"Int8\"",
        },
        ValueTestCase {
            description: "a trailing comma makes a single item a tuple",
            sql: "SELECT (7,)",
            pointer: "/0/select/expressions/0/tuple/expressions/0/literal/value",
            expected_json: "\"7\"",
        },
        ValueTestCase {
            description: "the per-group count follows the comma",
            sql: "SELECT a FROM t LIMIT 2, 3 BY a LIMIT 5 OFFSET 4",
            pointer: "/0/select/limit_by_count/literal/value",
            expected_json: "\"3\"",
        },
        ValueTestCase {
            description: "the query offset belongs to the final limit",
            sql: "SELECT a FROM t LIMIT 2, 3 BY a LIMIT 5 OFFSET 4",
            pointer: "/0/select/offset/this/literal/value",
            expected_json: "\"4\"",
        },
        ValueTestCase {
            description: "LIMIT n BY keeps its columns",
            sql: "SELECT a FROM t ORDER BY a LIMIT 1 BY a",
            pointer: "/0/select/limit_by/0/column/name/name",
            expected_json: "\"a\"",
        },
        ValueTestCase {
            description: "DELETE keeps its settings",
            sql: "DELETE FROM t WHERE x = 1 SETTINGS lightweight_deletes_sync = 2",
            pointer: "/0/delete/settings/0/eq/left/column/name/name",
            expected_json: "\"lightweight_deletes_sync\"",
        },
        ValueTestCase {
            description: "INSERT ... FORMAT keeps the format name separate from the data",
            sql: "INSERT INTO t FORMAT CSV\n1,2",
            pointer: "/0/insert/query/function/args/0/identifier/name",
            expected_json: "\"CSV\"",
        },
        ValueTestCase {
            description: "VALUES data errors belong to the input format, up to the statement boundary",
            sql: "INSERT INTO t (* EXCEPT (c2)) VALUES (, 2); SELECT 3",
            pointer: "/0/insert/query/function/args/0/literal/value",
            expected_json: "\" (, 2)\"",
        },
        ValueTestCase {
            description: "VALUES keeps expression rows when available",
            sql: "INSERT INTO t VALUES (1), (3)",
            pointer: "/0/insert/values/1/0/literal/value",
            expected_json: "\"3\"",
        },
        ValueTestCase {
            description: "a qualified USING column keeps its last part",
            sql: "SELECT * FROM a JOIN b USING (a.k)",
            pointer: "/0/select/joins/0/using/0/name",
            expected_json: "\"k\"",
        },
        ValueTestCase {
            description: "CREATE FUNCTION preserves the cluster alongside the lambda",
            sql: "CREATE FUNCTION add_one ON CLUSTER analytics AS (x) -> x + 1",
            pointer: "/0/create_function/options/0/on_cluster/this/identifier/name",
            expected_json: "\"analytics\"",
        },
        ValueTestCase {
            description: "TRUNCATE keeps its table",
            sql: "TRUNCATE TABLE analytics.orders",
            pointer: "/0/truncate/table/schema/name",
            expected_json: "\"analytics\"",
        },
        ValueTestCase {
            description: "TRUNCATE without TABLE can still request SYNC",
            sql: "TRUNCATE orders SYNC",
            pointer: "/0/truncate/sync",
            expected_json: "true",
        },
        ValueTestCase {
            description: "INSERT retains an explicit TABLE",
            sql: "INSERT INTO TABLE orders SELECT 1",
            pointer: "/0/insert/table_keyword",
            expected_json: "true",
        },
        ValueTestCase {
            description: "a codec chain keeps the compression level of the second codec",
            sql: "CREATE TABLE orders (id UInt64 CODEC(Delta, ZSTD(3))) ENGINE = Memory",
            pointer: "/0/create_table/columns/0/codecs/1/function/args/0/literal/value",
            expected_json: "\"3\"",
        },
        ValueTestCase {
            description: "a temporary table is marked temporary",
            sql: "CREATE TEMPORARY TABLE scratch AS SELECT * FROM orders",
            pointer: "/0/create_table/temporary",
            expected_json: "true",
        },
        ValueTestCase {
            description: "ALTER ... DELETE keeps its predicate",
            sql: "ALTER TABLE orders DELETE WHERE id = 1",
            pointer: "/0/alter_table/actions/0/Delete/where_clause/eq/left/column/name/name",
            expected_json: "\"id\"",
        },
        ValueTestCase {
            description: "INTO OUTFILE keeps its file",
            sql: "SELECT * FROM orders INTO OUTFILE 'x.csv' AND STDOUT",
            pointer: "/0/select/into/this/literal/value",
            expected_json: "\"x.csv\"",
        },
        ValueTestCase {
            description: "INTO OUTFILE keeps its modifiers",
            sql: "SELECT * FROM orders INTO OUTFILE 'x.csv' AND STDOUT",
            pointer: "/0/select/into/expressions/0/var/this",
            expected_json: "\"AND STDOUT\"",
        },
        ValueTestCase {
            description: "PARALLEL WITH keeps all statements in order",
            sql: "SELECT 2 PARALLEL WITH SELECT 5 PARALLEL WITH SELECT 7",
            pointer: "/0/utility_statement/operands/2/select/expressions/0/literal/value",
            expected_json: "\"7\"",
        },
        ValueTestCase {
            description: "EXPLAIN keeps settings separate from the subject and output format",
            sql: "EXPLAIN PLAN indexes = 1 SELECT 3 FORMAT TSV",
            pointer: "/0/utility_statement/options/1/eq/left/column/name/name",
            expected_json: "\"indexes\"",
        },
        ValueTestCase {
            description: "OPTIMIZE preserves FINAL as an option",
            sql: "OPTIMIZE TABLE orders FINAL",
            pointer: "/0/utility_statement/options/0/var/this",
            expected_json: "\"FINAL\"",
        },
        ValueTestCase {
            description: "an ALTER keeps the column assigned by UPDATE",
            sql: "ALTER TABLE orders UPDATE a = 1 IN PARTITION 42 WHERE b = 2",
            pointer: "/0/alter_table/actions/0/Operation/operands/0/eq/left/identifier/name",
            expected_json: "\"a\"",
        },
    ];
    for test_case in test_cases {
        let parsed = parse_strict(test_case.sql).expect(test_case.description);
        assert!(parsed.gaps.is_empty(), "{}", test_case.description);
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
fn given_with_expressions_when_serializing_then_only_written_aliases_appear() {
    let test_cases = [
        ValueTestCase {
            description: "an unnamed WITH item has no alias",
            sql: "WITH c1 SELECT c1 FROM t1 JOIN (SELECT 1) ON c1",
            pointer: "/0/select/with/ctes/0",
            expected_json: "false",
        },
        ValueTestCase {
            description: "a quoted WITH alias is present",
            sql: "WITH c2 AS \"x\" SELECT x",
            pointer: "/0/select/with/ctes/0",
            expected_json: "true",
        },
    ];
    for test_case in test_cases {
        let parsed = parse_strict(test_case.sql).expect(test_case.description);
        let tree = serde_json::to_value(&parsed.statements).expect(test_case.description);
        let item = tree
            .pointer(test_case.pointer)
            .expect(test_case.description);
        assert_eq!(
            item.get("alias").is_some().to_string(),
            test_case.expected_json,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_two_spellings_when_parsing_then_only_the_same_spelling_gives_the_same_tree() {
    let test_cases = [
        SpellingTestCase {
            description: "a quoted alias retains its delimiter",
            sql: "SELECT 1 AS `c 1`",
            other_sql: "SELECT 1 AS \"c 1\"",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "projection comments retain their position",
            sql: "SELECT /* x */ 1",
            other_sql: "SELECT 1 /* x */",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "a trailing line comment retains its delimiter",
            sql: "SELECT 1 # x\n",
            other_sql: "SELECT 1 -- x\n",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "a table IN operand retains its database",
            sql: "SELECT 1 GLOBAL NOT IN db.t",
            other_sql: "SELECT 1 GLOBAL NOT IN t",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "each JSON array path segment survives",
            sql: "SELECT c.a[][].b FROM t",
            other_sql: "SELECT c.a[].b FROM t",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "strictness affects how many matching rows a join returns",
            sql: "SELECT a FROM t GLOBAL ANY LEFT JOIN u USING a",
            other_sql: "SELECT a FROM t GLOBAL ALL LEFT JOIN u USING a",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "a column transform retains its lambda body",
            sql: "SELECT * APPLY(x -> x + 1) FROM t",
            other_sql: "SELECT * APPLY(x -> x + 2) FROM t",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "interpolation retains the expression for each filled value",
            sql: "SELECT x FROM t ORDER BY x WITH FILL INTERPOLATE (x AS 2)",
            other_sql: "SELECT x FROM t ORDER BY x WITH FILL INTERPOLATE (x AS 3)",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "LIMIT retains comma and OFFSET spellings",
            sql: "SELECT 1 LIMIT 1, 2",
            other_sql: "SELECT 1 LIMIT 2 OFFSET 1",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "explicit ALL survives aggregate parsing",
            sql: "SELECT sum(ALL 1)",
            other_sql: "SELECT sum(1)",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "table function settings stay inside the call",
            sql: "SELECT * FROM executable('script', TSV, 'x Int32', (SELECT 1), SETTINGS max_threads=1)",
            other_sql: "SELECT * FROM executable('script', TSV, 'x Int32', (SELECT 1)) SETTINGS max_threads=1",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "unwrapped settings apply to ALTER, not the modified column",
            sql: "ALTER TABLE t MODIFY COLUMN x UInt64 SETTINGS mutations_sync = 1",
            other_sql: "ALTER TABLE t MODIFY COLUMN x UInt64 SETTINGS (mutations_sync = 1)",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "spacing alone leaves the tree as it is",
            sql: "SELECT a = b",
            other_sql: "SELECT a  =  b",
            expected_same_tree: true,
        },
        SpellingTestCase {
            description: "t.N differs from the tupleElement call it means",
            sql: "SELECT t.1 FROM x",
            other_sql: "SELECT tupleElement(t, 1) FROM x",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "== differs from =",
            sql: "SELECT a == b",
            other_sql: "SELECT a = b",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "!= differs from <>",
            sql: "SELECT a != b",
            other_sql: "SELECT a <> b",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "IS NOT DISTINCT FROM differs from <=>",
            sql: "SELECT a IS NOT DISTINCT FROM b",
            other_sql: "SELECT a <=> b",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "a heredoc differs from the quoted string it holds",
            sql: "SELECT $$a$$",
            other_sql: "SELECT 'a'",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "binary digits differ from the text of the literal",
            sql: "SELECT b'1101'",
            other_sql: "SELECT 'b''1101'''",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "hex bytes differ from the text of the literal",
            sql: "SELECT x'c0fe'",
            other_sql: "SELECT 'x''c0fe'''",
            expected_same_tree: false,
        },
        SpellingTestCase {
            description: "the ternary differs from the if call",
            sql: "SELECT a ? b : c",
            other_sql: "SELECT if(a, b, c)",
            expected_same_tree: false,
        },
    ];

    for test_case in test_cases {
        let parsed = parse_strict(test_case.sql).expect(test_case.description);
        let other = parse_strict(test_case.other_sql).expect(test_case.description);
        assert_eq!(
            parsed.statements == other.statements,
            test_case.expected_same_tree,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_nesting_on_a_2_mb_stack_when_parsing_and_serializing_then_deep_input_is_refused_cleanly() {
    let test_cases = [
        DepthTestCase {
            description: "parentheses, 60 deep",
            build: |n| format!("SELECT {}1{}", "(".repeat(n), ")".repeat(n)),
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "parentheses, 1500 deep",
            build: |n| format!("SELECT {}1{}", "(".repeat(n), ")".repeat(n)),
            depth: 1500,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "array literals, 60 deep",
            build: |n| format!("SELECT {}1{}", "[".repeat(n), "]".repeat(n)),
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "array literals, 1500 deep",
            build: |n| format!("SELECT {}1{}", "[".repeat(n), "]".repeat(n)),
            depth: 1500,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "function calls, 60 deep",
            build: |n| format!("SELECT {}1{}", "f(".repeat(n), ")".repeat(n)),
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "function calls, 1500 deep",
            build: |n| format!("SELECT {}1{}", "f(".repeat(n), ")".repeat(n)),
            depth: 1500,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "alternating NOT and minus, 60 deep",
            build: |n| format!("SELECT {}1", "NOT - ".repeat(n / 2)),
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "alternating NOT and minus, 1500 deep",
            build: |n| format!("SELECT {}1", "NOT - ".repeat(n / 2)),
            depth: 1500,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "subqueries, 60 deep",
            build: |n| {
                format!(
                    "SELECT * FROM {}SELECT 1{}",
                    "(SELECT * FROM (".repeat(n),
                    "))".repeat(n)
                )
            },
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "subqueries, 1500 deep",
            build: |n| {
                format!(
                    "SELECT * FROM {}SELECT 1{}",
                    "(SELECT * FROM (".repeat(n),
                    "))".repeat(n)
                )
            },
            depth: 1500,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "CASE in CASE, 60 deep",
            build: |n| {
                format!(
                    "SELECT {}1{}",
                    "CASE WHEN 1 THEN ".repeat(n),
                    " END".repeat(n)
                )
            },
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "CASE in CASE, 1500 deep",
            build: |n| {
                format!(
                    "SELECT {}1{}",
                    "CASE WHEN 1 THEN ".repeat(n),
                    " END".repeat(n)
                )
            },
            depth: 1500,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "alternating Array and Nullable types, 60 deep",
            build: |n| {
                format!(
                    "SELECT CAST(1 AS {}Int8{})",
                    "Array(Nullable(".repeat(n / 2),
                    "))".repeat(n / 2)
                )
            },
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "alternating Array and Nullable types, 1500 deep",
            build: |n| {
                format!(
                    "SELECT CAST(1 AS {}Int8{})",
                    "Array(Nullable(".repeat(n / 2),
                    "))".repeat(n / 2)
                )
            },
            depth: 1500,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "alternating Array and Tuple types after ::, 60 deep",
            build: |n| {
                format!(
                    "SELECT 1::{}Int8{}",
                    "Array(Tuple(".repeat(n / 2),
                    "))".repeat(n / 2)
                )
            },
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "alternating Array and Tuple types after ::, 1500 deep",
            build: |n| {
                format!(
                    "SELECT 1::{}Int8{}",
                    "Array(Tuple(".repeat(n / 2),
                    "))".repeat(n / 2)
                )
            },
            depth: 1500,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "named Tuple column types, 60 deep",
            build: |n| {
                format!(
                    "CREATE TABLE t (c {}Int8{}) ENGINE = Memory",
                    "Tuple(a ".repeat(n),
                    ")".repeat(n)
                )
            },
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "named Tuple column types, 1500 deep",
            build: |n| {
                format!(
                    "CREATE TABLE t (c {}Int8{}) ENGINE = Memory",
                    "Tuple(a ".repeat(n),
                    ")".repeat(n)
                )
            },
            depth: 1500,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "parentheses, 100000 deep",
            build: |n| format!("SELECT {}1{}", "(".repeat(n), ")".repeat(n)),
            depth: 100_000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "alternating Array and Nullable types, 100000 deep",
            build: |n| {
                format!(
                    "SELECT CAST(1 AS {}Int8{})",
                    "Array(Nullable(".repeat(n / 2),
                    "))".repeat(n / 2)
                )
            },
            depth: 100_000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "named Tuple column types, 100000 deep",
            build: |n| {
                format!(
                    "CREATE TABLE t (c {}Int8{}) ENGINE = Memory",
                    "Tuple(a ".repeat(n),
                    ")".repeat(n)
                )
            },
            depth: 100_000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of parenthesised ternaries, 60 deep",
            build: |n| format!("SELECT {}0", "(a ? 1 : ".repeat(n)) + &")".repeat(n),
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "a chain of parenthesised ternaries, 5000 deep",
            build: |n| format!("SELECT {}0", "(a ? 1 : ".repeat(n)) + &")".repeat(n),
            depth: 5000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of parenthesised ternaries, 100000 deep",
            build: |n| format!("SELECT {}0", "(a ? 1 : ".repeat(n)) + &")".repeat(n),
            depth: 100_000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of tuple indexes, 60 deep",
            build: |n| format!("SELECT x{}", ".1".repeat(n)),
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "a chain of tuple indexes, 5000 deep",
            build: |n| format!("SELECT x{}", ".1".repeat(n)),
            depth: 5000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of tuple indexes, 100000 deep",
            build: |n| format!("SELECT x{}", ".1".repeat(n)),
            depth: 100_000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of :: casts, 60 deep",
            build: |n| format!("SELECT 1{}", "::Int32".repeat(n)),
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "a chain of :: casts, 5000 deep",
            build: |n| format!("SELECT 1{}", "::Int32".repeat(n)),
            depth: 5000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of :: casts, 100000 deep",
            build: |n| format!("SELECT 1{}", "::Int32".repeat(n)),
            depth: 100_000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of subscripts, 60 deep",
            build: |n| format!("SELECT x{}", "[1]".repeat(n)),
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "a chain of subscripts, 5000 deep",
            build: |n| format!("SELECT x{}", "[1]".repeat(n)),
            depth: 5000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of subscripts, 100000 deep",
            build: |n| format!("SELECT x{}", "[1]".repeat(n)),
            depth: 100_000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of IS NULL tests, 60 deep",
            build: |n| format!("SELECT a{}", " IS NULL".repeat(n)),
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "a chain of IS NULL tests, 5000 deep",
            build: |n| format!("SELECT a{}", " IS NULL".repeat(n)),
            depth: 5000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of IS NULL tests, 100000 deep",
            build: |n| format!("SELECT a{}", " IS NULL".repeat(n)),
            depth: 100_000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of UNION ALL, 60 deep",
            build: |n| format!("SELECT 1{}", " UNION ALL SELECT 1".repeat(n)),
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "a chain of UNION ALL, 5000 deep",
            build: |n| format!("SELECT 1{}", " UNION ALL SELECT 1".repeat(n)),
            depth: 5000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of UNION ALL, 100000 deep",
            build: |n| format!("SELECT 1{}", " UNION ALL SELECT 1".repeat(n)),
            depth: 100_000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a dotted column name, 60 deep",
            build: |n| format!("SELECT x{}", ".a".repeat(n)),
            depth: 60,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "a dotted column name, 5000 deep",
            build: |n| format!("SELECT x{}", ".a".repeat(n)),
            depth: 5000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a dotted column name, 100000 deep",
            build: |n| format!("SELECT x{}", ".a".repeat(n)),
            depth: 100_000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a flat chain of +, 150 deep",
            build: |n| format!("SELECT 1{}", " + 1".repeat(n)),
            depth: 150,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "a flat chain of AND, 150 deep",
            build: |n| format!("SELECT 1{}", " AND 1".repeat(n)),
            depth: 150,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "a chain of 10 :: casts in each of 10 nested parentheses",
            build: |n| {
                format!(
                    "SELECT {}x{}",
                    "(".repeat(n),
                    format!("{})", "::Int32".repeat(n)).repeat(n)
                )
            },
            depth: 10,
            expected_outcome: Ok(1),
        },
        DepthTestCase {
            description: "a chain of 60 :: casts in each of 60 nested parentheses",
            build: |n| {
                format!(
                    "SELECT {}x{}",
                    "(".repeat(n),
                    format!("{})", "::Int32".repeat(n)).repeat(n)
                )
            },
            depth: 60,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of 120 tuple indexes in each of 30 nested parentheses",
            build: |n| {
                format!(
                    "SELECT {}x{}",
                    "(".repeat(n / 4),
                    format!("{})", ".1".repeat(n)).repeat(n / 4)
                )
            },
            depth: 120,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of 120 subscripts in each of 30 nested parentheses",
            build: |n| {
                format!(
                    "SELECT {}x{}",
                    "(".repeat(n / 4),
                    format!("{})", "[1]".repeat(n)).repeat(n / 4)
                )
            },
            depth: 120,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of 120 IS NULL tests in each of 30 nested parentheses",
            build: |n| {
                format!(
                    "SELECT {}x{}",
                    "(".repeat(n / 4),
                    format!("{})", " IS NULL".repeat(n)).repeat(n / 4)
                )
            },
            depth: 120,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a chain of 120 UNION ALL in each of 30 nested parenthesised queries",
            build: |n| {
                let mut sql: String = "SELECT 1".to_owned();
                for _ in 0..n / 4 {
                    sql = format!("({sql}){}", " UNION ALL SELECT 1".repeat(n));
                }
                sql
            },
            depth: 120,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "position(x IN s) over 60 :: casts in each of 60 nested parentheses",
            build: |n| {
                let deep: String = format!(
                    "{}x{}",
                    "(".repeat(n),
                    format!("{})", "::Int32".repeat(n)).repeat(n)
                );
                format!("SELECT position({deep} IN 'a') FROM t")
            },
            depth: 60,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "an aggregate FILTER over 60 :: casts in each of 60 nested parentheses",
            build: |n| {
                let deep: String = format!(
                    "{}x{}",
                    "(".repeat(n),
                    format!("{})", "::Int32".repeat(n)).repeat(n)
                );
                format!("SELECT count() FILTER (WHERE {deep}) FROM t")
            },
            depth: 60,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
        DepthTestCase {
            description: "a derived table of 2000 UNION ALL branches",
            build: |n| {
                format!(
                    "SELECT * FROM (SELECT 1{}) s",
                    " UNION ALL SELECT 1".repeat(n)
                )
            },
            depth: 2000,
            expected_outcome: Err("Maximum parse depth exceeded"),
        },
    ];
    for test_case in test_cases {
        let sql: String = (test_case.build)(test_case.depth);
        let outcome: Result<usize, String> = std::thread::Builder::new()
            .stack_size(SMALL_STACK)
            .spawn(move || {
                parse(&sql)
                    .map(|parsed| {
                        serde_json::to_string(&parsed.statements)
                            .map_or(0, |_| parsed.statements.len())
                    })
                    .map_err(|error| error.message)
            })
            .expect(test_case.description)
            .join()
            .expect(test_case.description);
        assert_eq!(
            outcome,
            test_case.expected_outcome.map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

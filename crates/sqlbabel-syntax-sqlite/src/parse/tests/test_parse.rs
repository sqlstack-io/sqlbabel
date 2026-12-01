//! Verdicts and trees of the SQLite parser, as SQLite 3.53.4's `sqlite3_prepare_v2` parses.

use crate::parse::constants::{INCOMPLETE_INPUT, TOO_DEEP, UNSUPPORTED_FRAME};
use crate::parse::main::parse::parse;
use crate::parse::tests::helpers::written;
use crate::parse::tests::test_types::{
    FieldTestCase, FoldTestCase, NestingTestCase, SerializedNestingTestCase, ShapeTestCase,
    VerdictTestCase,
};
use serde_json::Value;

/// The stack of the thread the nesting cases run on: Rust's default for a spawned thread.
const TEST_STACK: usize = 2 * 1024 * 1024;

#[test]
fn given_deep_nesting_when_parsing_then_it_fails_cleanly_without_overflowing_the_stack() {
    let test_cases = [
        NestingTestCase {
            description: "parentheses",
            prefix: "(",
            core: "1",
            suffix: ")",
            expected_message: TOO_DEEP,
        },
        NestingTestCase {
            description: "prefix operators",
            prefix: "- ",
            core: "1",
            suffix: "",
            expected_message: TOO_DEEP,
        },
        NestingTestCase {
            description: "NOT",
            prefix: "NOT ",
            core: "1",
            suffix: "",
            expected_message: TOO_DEEP,
        },
        NestingTestCase {
            description: "a chain of additions",
            prefix: "",
            core: "1",
            suffix: " + 1",
            expected_message: TOO_DEEP,
        },
        NestingTestCase {
            description: "calls",
            prefix: "abs(",
            core: "1",
            suffix: ")",
            expected_message: TOO_DEEP,
        },
        NestingTestCase {
            description: "scalar subqueries",
            prefix: "(SELECT ",
            core: "1",
            suffix: ")",
            expected_message: TOO_DEEP,
        },
        NestingTestCase {
            description: "IN lists",
            prefix: "1 IN (",
            core: "1",
            suffix: ")",
            expected_message: TOO_DEEP,
        },
        NestingTestCase {
            description: "CASE",
            prefix: "CASE WHEN 1 THEN ",
            core: "1",
            suffix: " END",
            expected_message: TOO_DEEP,
        },
    ];
    for test_case in test_cases {
        let sql: String = format!(
            "SELECT {}{}{}",
            test_case.prefix.repeat(1500),
            test_case.core,
            test_case.suffix.repeat(1500)
        );
        let refused: Option<(String, bool)> = std::thread::Builder::new()
            .stack_size(TEST_STACK)
            .spawn(move || parse(&sql).err().map(|error| (error.message, error.syntax)))
            .expect("a thread")
            .join()
            .expect("no stack overflow");
        assert_eq!(
            refused,
            Some((test_case.expected_message.to_owned(), false)),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_queries_when_parsing_then_the_verdicts_match_sqlite() {
    let test_cases = [
        VerdictTestCase {
            description: "the constructs SQLBuild generates, with every identifier quote",
            sql: "WITH totals AS (SELECT customer_id, amount FROM [stg orders]) SELECT t.customer_id, `amount` || 'x', x'00ff', 0xFF, COALESCE(SUM(amount), 0), strftime('%Y', date('now')), ROW_NUMBER() OVER (PARTITION BY t.customer_id ORDER BY 1) FROM totals AS t LEFT JOIN o USING (customer_id) WHERE t.customer_id IN (1, 2) GROUP BY 1 UNION SELECT DISTINCT 1, 2, 3, 4, 5, 6, 7 FROM o",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "strings as names",
            sql: "SELECT 'a' FROM 'stg_orders' AS 'o'",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "a duplicate CTE name, compared without case",
            sql: "WITH a AS (SELECT 1), A AS (SELECT 1) SELECT 1",
            expected_verdict: Err("duplicate WITH table name: A"),
        },
        VerdictTestCase {
            description: "a duplicate CTE name raised only when the next token fits",
            sql: "WITH a AS (SELECT 1), a AS (SELECT 1) x",
            expected_verdict: Err("near \"x\": syntax error"),
        },
        VerdictTestCase {
            description: "NOT at the end of a FROM item",
            sql: "SELECT 1 FROM t NOT",
            expected_verdict: Err(INCOMPLETE_INPUT),
        },
        VerdictTestCase {
            description: "NOT before a token it cannot take",
            sql: "SELECT 1 FROM t NOT x",
            expected_verdict: Err("near \"x\": syntax error"),
        },
        VerdictTestCase {
            description: "a call cut off after its star",
            sql: "SELECT count(*",
            expected_verdict: Err(INCOMPLETE_INPUT),
        },
        VerdictTestCase {
            description: "ORDER BY before a compound operator",
            sql: "SELECT 1 ORDER BY 1 UNION SELECT 2",
            expected_verdict: Err("ORDER BY clause should come after UNION not before"),
        },
        VerdictTestCase {
            description: "the compound check raised only when the next token fits",
            sql: "SELECT 1 ORDER BY 1 UNION ! SELECT 2",
            expected_verdict: Err("unrecognized token: \"!\""),
        },
        VerdictTestCase {
            description: "a frame that starts after it ends",
            sql: "SELECT count(*) OVER (ORDER BY 1 RANGE 1 FOLLOWING)",
            expected_verdict: Err(UNSUPPORTED_FRAME),
        },
        VerdictTestCase {
            description: "the frame check raised only when the next token fits",
            sql: "SELECT count(*) OVER (ORDER BY 1 RANGE BETWEEN 1 FOLLOWING AND 1 PRECEDING x)",
            expected_verdict: Err("near \"x\": syntax error"),
        },
        VerdictTestCase {
            description: "ORDER BY in a window function's arguments",
            sql: "SELECT max(1 ORDER BY 1) OVER ()",
            expected_verdict: Err("ORDER BY may not be used with non-aggregate max()"),
        },
        VerdictTestCase {
            description: "a join word SQLite does not know",
            sql: "SELECT * FROM t1 LEFT t2 JOIN t3",
            expected_verdict: Err("unknown join type: LEFT t2"),
        },
        VerdictTestCase {
            description: "INDEXED BY on a FROM table",
            sql: "SELECT 1 FROM t1 INDEXED BY i1",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "IN of a table, unparenthesized",
            sql: "SELECT 1 IN t1",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "VACUUM of a schema into a file, as a tree",
            sql: "VACUUM main INTO ':memory:'",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "VACUUM INTO without its file",
            sql: "VACUUM INTO",
            expected_verdict: Err("incomplete input"),
        },
        VerdictTestCase {
            description: "ATTACH naming a keyword as its schema",
            sql: "ATTACH 1 AS SELECT",
            expected_verdict: Err("near \"SELECT\": syntax error"),
        },
        VerdictTestCase {
            description: "ANALYZE of a schema with no table after its dot",
            sql: "ANALYZE main .",
            expected_verdict: Err("incomplete input"),
        },
        VerdictTestCase {
            description: "REINDEX of a name with no schema before its dot",
            sql: "REINDEX . t1",
            expected_verdict: Err("near \".\": syntax error"),
        },
        VerdictTestCase {
            description: "DETACH without a schema",
            sql: "DETACH",
            expected_verdict: Err("incomplete input"),
        },
        VerdictTestCase {
            description: "a base window matched by its name as written, quotes included",
            sql: "SELECT count ( * ) OVER w1 FROM t1 WINDOW \"w2\" AS ( ) , w1 AS ( \"w2\" )",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "a quoted base window does not name the bare window",
            sql: "SELECT count ( * ) OVER w1 FROM t1 WINDOW w2 AS ( ) , w1 AS ( \"w2\" )",
            expected_verdict: Err("no such window: \"w2\""),
        },
        VerdictTestCase {
            description: "EXPLAIN QUERY without PLAN",
            sql: "EXPLAIN QUERY ALTER TABLE t1 RENAME TO t3",
            expected_verdict: Err("near \"ALTER\": syntax error"),
        },
    ];
    for test_case in test_cases {
        let verdict: Result<Vec<&str>, String> = parse(test_case.sql)
            .map(|parsed| parsed.gaps.iter().map(|gap| gap.construct).collect())
            .map_err(|error| error.message);
        assert_eq!(
            verdict,
            test_case
                .expected_verdict
                .map(<[&str]>::to_vec)
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_nesting_up_to_the_depth_limit_when_parsing_then_trees_serialize_on_a_small_stack() {
    let test_cases = [
        SerializedNestingTestCase {
            description: "derived tables at 999 levels, a tree about 2,000 deep",
            head: "SELECT * FROM ",
            prefix: "(SELECT * FROM ",
            core: "t",
            suffix: ")",
            depth: 999,
            expected_outcome: Ok(()),
        },
        SerializedNestingTestCase {
            description: "derived tables at 1,000 levels",
            head: "SELECT * FROM ",
            prefix: "(SELECT * FROM ",
            core: "t",
            suffix: ")",
            depth: 1000,
            expected_outcome: Err(TOO_DEEP),
        },
        SerializedNestingTestCase {
            description: "a chain of 998 ANDs",
            head: "SELECT 1",
            prefix: " AND 1",
            core: "",
            suffix: "",
            depth: 998,
            expected_outcome: Ok(()),
        },
        SerializedNestingTestCase {
            description: "a chain of 999 ANDs",
            head: "SELECT 1",
            prefix: " AND 1",
            core: "",
            suffix: "",
            depth: 999,
            expected_outcome: Err(TOO_DEEP),
        },
        SerializedNestingTestCase {
            description: "IN subqueries at 499 levels",
            head: "SELECT ",
            prefix: "1 IN (SELECT ",
            core: "1",
            suffix: ")",
            depth: 499,
            expected_outcome: Ok(()),
        },
        SerializedNestingTestCase {
            description: "IN subqueries at 999 levels",
            head: "SELECT ",
            prefix: "1 IN (SELECT ",
            core: "1",
            suffix: ")",
            depth: 999,
            expected_outcome: Err(TOO_DEEP),
        },
        SerializedNestingTestCase {
            description: "FROM parentheses at 999 levels, one table",
            head: "SELECT 1 FROM ",
            prefix: "(",
            core: "t",
            suffix: ")",
            depth: 999,
            expected_outcome: Ok(()),
        },
    ];
    for test_case in test_cases {
        let sql: String = format!(
            "{}{}{}{}",
            test_case.head,
            test_case.prefix.repeat(test_case.depth),
            test_case.core,
            test_case.suffix.repeat(test_case.depth)
        );
        let outcome: Result<(), String> = std::thread::Builder::new()
            .stack_size(TEST_STACK)
            .spawn(move || {
                parse(&sql)
                    .map_err(|error| error.message)
                    .and_then(|parsed| {
                        serde_json::to_string(&parsed.statements)
                            .map(|_| ())
                            .map_err(|error| error.to_string())
                    })
            })
            .expect("a thread")
            .join()
            .expect("no stack overflow");
        assert_eq!(
            outcome,
            test_case.expected_outcome.map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_sqlbuild_type_markers_when_parsing_then_they_are_annotations() {
    let test_cases = [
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
            description: "a type marker whose type text SQLite's typetoken does not read stays a call",
            sql: "SELECT __polyglot_typed(x, 'int(') FROM t",
            pointer: "/0/select/expressions/0",
            expected_node: "function",
        },
        ShapeTestCase {
            description: "a type marker with an empty type stays a call, a conservative choice since SQLite accepts an empty typetoken",
            sql: "SELECT __polyglot_typed(x, '') FROM t",
            pointer: "/0/select/expressions/0",
            expected_node: "function",
        },
        ShapeTestCase {
            description: "any run of names is an SQLite type, so it asserts a custom type",
            sql: "SELECT __polyglot_typed(x, 'int garbage') FROM t",
            pointer: "/0/select/expressions/0/annotated/type_assertion",
            expected_node: "name",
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
fn given_statements_other_than_queries_when_parsing_then_the_verdicts_match_sqlite() {
    let test_cases = [
        VerdictTestCase {
            description: "CREATE TABLE with every kind of column and table constraint",
            sql: "CREATE TEMP TABLE IF NOT EXISTS t9 (a INTEGER PRIMARY KEY DESC ON CONFLICT FAIL, b TEXT CONSTRAINT nn NOT NULL DEFAULT 'x' COLLATE NOCASE, c REFERENCES t1 (c1) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED, d AS (a + 1) STORED, CONSTRAINT k UNIQUE (b, c) ON CONFLICT IGNORE, CHECK (a > 0), FOREIGN KEY (c) REFERENCES t2 (c1)) WITHOUT ROWID",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "GENERATED ALWAYS read into the type and stripped from it",
            sql: "CREATE TABLE t9 (a INT GENERATED ALWAYS AS (1) VIRTUAL, b)",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "CREATE TABLE AS a query",
            sql: "CREATE TABLE t9 AS SELECT 1",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "a partial unique index on keys with a collation and an order",
            sql: "CREATE UNIQUE INDEX IF NOT EXISTS i9 ON t1 (c1 COLLATE NOCASE DESC, c2) WHERE c1 > 0",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "a temporary view with column names",
            sql: "CREATE TEMP VIEW v9 (x) AS SELECT 1",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "DROP TABLE of a qualified name",
            sql: "DROP TABLE IF EXISTS main.t1",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "every ALTER TABLE action",
            sql: "ALTER TABLE t1 RENAME TO t3; ALTER TABLE t1 RENAME COLUMN c1 TO c3; ALTER TABLE t1 ADD COLUMN c3 INTEGER NOT NULL DEFAULT 0; ALTER TABLE t1 DROP c2; ALTER TABLE t1 DROP CONSTRAINT k1; ALTER TABLE t1 ALTER c1 DROP NOT NULL; ALTER TABLE t1 ALTER COLUMN c1 SET NOT NULL; ALTER TABLE t1 ADD CONSTRAINT k CHECK (c1 > 0) ON CONFLICT ABORT",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "INSERT OR IGNORE with a CTE, an alias, an upsert and RETURNING",
            sql: "WITH w AS (SELECT 1) INSERT OR IGNORE INTO t1 AS x (c1, c2) VALUES (1, 2) ON CONFLICT (c1) DO UPDATE SET c2 = excluded.c2 WHERE c2 > 0 RETURNING *",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "an upsert after a query with a WHERE",
            sql: "INSERT INTO t1 SELECT * FROM t2 WHERE 1 ON CONFLICT DO NOTHING",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "UPDATE with a row assignment, FROM and RETURNING, and DELETE with an alias",
            sql: "UPDATE t1 AS x SET c1 = 1, (c2, c1) = (2, 3) FROM t2 WHERE x.c1 = t2.c1 RETURNING c1; DELETE FROM t1 AS x WHERE c1 = 1 RETURNING c2",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "transactions and PRAGMA",
            sql: "BEGIN IMMEDIATE TRANSACTION; COMMIT TRANSACTION; END; ROLLBACK TO SAVEPOINT s1; PRAGMA main.cache_size = -2000; PRAGMA table_info(t1)",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "a table PRIMARY KEY's AUTOINCREMENT, as a tree",
            sql: "CREATE TABLE t9 (a INTEGER, PRIMARY KEY (a AUTOINCREMENT))",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "AUTOINCREMENT before the key's column",
            sql: "CREATE TABLE t3 ( c1 INTEGER , PRIMARY KEY ( AUTOINCREMENT ) ON CONFLICT ABORT )",
            expected_verdict: Err("near \"AUTOINCREMENT\": syntax error"),
        },
        VerdictTestCase {
            description: "a CHECK that takes the name of an earlier CONSTRAINT as a gap",
            sql: "CREATE TABLE t9 (a CONSTRAINT k CHECK (a < 5), CHECK (a > 0))",
            expected_verdict: Ok(&["constraint_name"]),
        },
        VerdictTestCase {
            description: "ON INSERT in a foreign key as a gap",
            sql: "CREATE TABLE t9 (a REFERENCES t1 ON INSERT CASCADE)",
            expected_verdict: Ok(&["foreign_key_action"]),
        },
        VerdictTestCase {
            description: "an index name with a schema, as a tree",
            sql: "CREATE INDEX main.i9 ON t1 (c1)",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "an index name with no schema before its dot",
            sql: "CREATE INDEX . i2 ON t1 ( c1 )",
            expected_verdict: Err("near \".\": syntax error"),
        },
        VerdictTestCase {
            description: "a view whose query names an index",
            sql: "CREATE VIEW v9 AS SELECT 1 FROM t1 INDEXED BY i1",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "DROP TRIGGER with IF EXISTS and a schema, as a tree",
            sql: "DROP TRIGGER IF EXISTS main . r1",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "DROP TRIGGER without a name",
            sql: "DROP TRIGGER",
            expected_verdict: Err("incomplete input"),
        },
        VerdictTestCase {
            description: "DROP TRIGGER IF without EXISTS",
            sql: "DROP TRIGGER IF r1",
            expected_verdict: Err("near \"r1\": syntax error"),
        },
        VerdictTestCase {
            description: "a trigger with every clause, as a tree",
            sql: "CREATE TEMP TRIGGER IF NOT EXISTS r1 BEFORE UPDATE OF c1 , c2 ON main . t1 FOR EACH ROW WHEN 1 BEGIN UPDATE t2 SET c1 = 1 ; UPDATE t2 SET c1 = 1 ; END",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "a temporary trigger with a schema",
            sql: "CREATE TEMP TRIGGER main . r9 DELETE ON t1 BEGIN SELECT 1 ; END",
            expected_verdict: Err("temporary trigger may not have qualified name"),
        },
        VerdictTestCase {
            description: "a trigger with an empty program",
            sql: "CREATE TRIGGER r2 DELETE ON t1 BEGIN ; END",
            expected_verdict: Err("near \";\": syntax error"),
        },
        VerdictTestCase {
            description: "a trigger program with an expression for a statement",
            sql: "CREATE TRIGGER r2 DELETE ON t1 BEGIN 1 ; END",
            expected_verdict: Err("near \"1\": syntax error"),
        },
        VerdictTestCase {
            description: "a trigger program without END",
            sql: "CREATE TRIGGER r2 DELETE ON t1 BEGIN UPDATE t2 SET c1 = 1 ;",
            expected_verdict: Err("incomplete input"),
        },
        VerdictTestCase {
            description: "INSTEAD without OF",
            sql: "CREATE TRIGGER r2 INSTEAD DELETE ON t1 BEGIN UPDATE t2 SET c1 = 1 ; END",
            expected_verdict: Err("near \"DELETE\": syntax error"),
        },
        VerdictTestCase {
            description: "UPDATE OF without its columns",
            sql: "CREATE TRIGGER r2 UPDATE OF ON t1 BEGIN UPDATE t2 SET c1 = 1 ; END",
            expected_verdict: Err("near \"ON\": syntax error"),
        },
        VerdictTestCase {
            description: "FOR EACH without ROW",
            sql: "CREATE TRIGGER r2 DELETE ON t1 FOR EACH BEGIN UPDATE t2 SET c1 = 1 ; END",
            expected_verdict: Err("near \"BEGIN\": syntax error"),
        },
        VerdictTestCase {
            description: "RAISE with no kind",
            sql: "CREATE TRIGGER r2 AFTER INSERT ON t1 BEGIN SELECT RAISE ( ) ; END",
            expected_verdict: Err("near \")\": syntax error"),
        },
        VerdictTestCase {
            description: "RAISE ROLLBACK without its message",
            sql: "CREATE TRIGGER r2 AFTER INSERT ON t1 BEGIN SELECT RAISE ( ROLLBACK , ) ; END",
            expected_verdict: Err("near \")\": syntax error"),
        },
        VerdictTestCase {
            description: "a schema on a trigger program's table",
            sql: "CREATE TRIGGER r DELETE ON t1 BEGIN DELETE FROM main.t2 ; END",
            expected_verdict: Err(
                "qualified table names are not allowed on INSERT, UPDATE, and DELETE statements within triggers",
            ),
        },
        VerdictTestCase {
            description: "an alias on a trigger program's table",
            sql: "CREATE TRIGGER r DELETE ON t1 BEGIN UPDATE t2 AS a SET c1 = 1 ; END",
            expected_verdict: Err("near \"AS\": syntax error"),
        },
        VerdictTestCase {
            description: "INDEXED BY in a trigger program",
            sql: "CREATE TRIGGER r DELETE ON t1 BEGIN UPDATE t2 INDEXED BY i1 SET c1 = 1 ; END",
            expected_verdict: Err(
                "the INDEXED BY clause is not allowed on UPDATE or DELETE statements within triggers",
            ),
        },
        VerdictTestCase {
            description: "NOT INDEXED in a trigger program",
            sql: "CREATE TRIGGER r DELETE ON t1 BEGIN DELETE FROM t2 NOT INDEXED ; END",
            expected_verdict: Err(
                "the NOT INDEXED clause is not allowed on UPDATE or DELETE statements within triggers",
            ),
        },
        VerdictTestCase {
            description: "INDEXED BY on a trigger program's FROM table",
            sql: "CREATE TRIGGER r AFTER INSERT ON t1 BEGIN SELECT c1 FROM t2 INDEXED BY i1 ; UPDATE t2 SET c1 = 1 FROM t3 NOT INDEXED ; END",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "RETURNING after a trigger program's DELETE",
            sql: "CREATE TRIGGER r DELETE ON t1 BEGIN DELETE FROM t2 RETURNING * ; END",
            expected_verdict: Err("near \"RETURNING\": syntax error"),
        },
        VerdictTestCase {
            description: "RETURNING after a trigger program's INSERT",
            sql: "CREATE TRIGGER r DELETE ON t1 BEGIN INSERT INTO t2 VALUES (1, 2) RETURNING * ; END",
            expected_verdict: Err("cannot use RETURNING in a trigger"),
        },
        VerdictTestCase {
            description: "DEFAULT VALUES in a trigger program",
            sql: "CREATE TRIGGER r DELETE ON t1 BEGIN INSERT INTO t2 DEFAULT VALUES ; END",
            expected_verdict: Err("near \"DEFAULT\": syntax error"),
        },
        VerdictTestCase {
            description: "WITH before a trigger program's UPDATE",
            sql: "CREATE TRIGGER r DELETE ON t1 BEGIN WITH w AS (SELECT 1) UPDATE t2 SET c1 = 1 ; END",
            expected_verdict: Err("near \"UPDATE\": syntax error"),
        },
        VerdictTestCase {
            description: "a trigger program's WITH query, REPLACE and UPDATE OR with FROM",
            sql: "CREATE TRIGGER r DELETE ON t1 BEGIN WITH w AS (SELECT 1) SELECT * FROM w ; REPLACE INTO t2 VALUES (1, 2) ; UPDATE OR IGNORE t2 SET c1 = 1 FROM t1 ; END",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "SET NOT NULL's conflict clause, as a tree",
            sql: "ALTER TABLE t1 ALTER c1 SET NOT NULL ON CONFLICT FAIL",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "a second upsert, as a tree",
            sql: "INSERT INTO t1 VALUES (1, 2) ON CONFLICT (c1) DO NOTHING ON CONFLICT DO NOTHING",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "an upsert after one with no conflict target",
            sql: "INSERT INTO t9 VALUES ( 1 , 2 ) ON CONFLICT DO NOTHING ON CONFLICT ( c1 ) DO NOTHING",
            expected_verdict: Err("near \"ON\": syntax error"),
        },
        VerdictTestCase {
            description: "UPDATE OR IGNORE, as a tree",
            sql: "UPDATE OR IGNORE t1 SET c1 = 1",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "UPDATE OR without its resolution",
            sql: "UPDATE OR t1 SET c1 = 1",
            expected_verdict: Err("near \"t1\": syntax error"),
        },
        VerdictTestCase {
            description: "DELETE with NOT INDEXED as the table's hint",
            sql: "DELETE FROM t1 NOT INDEXED",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "a virtual table whose module arguments nest parentheses and leave one empty",
            sql: "CREATE VIRTUAL TABLE t3 USING m1(a (b, c) d, , 'x')",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "a virtual table whose module arguments are never closed",
            sql: "CREATE VIRTUAL TABLE t3 USING m1 ( a1",
            expected_verdict: Err("incomplete input"),
        },
        VerdictTestCase {
            description: "a virtual table with no name before USING",
            sql: "CREATE VIRTUAL TABLE USING m1",
            expected_verdict: Err("near \"USING\": syntax error"),
        },
        VerdictTestCase {
            description: "a virtual table with IF EXISTS",
            sql: "CREATE VIRTUAL TABLE IF EXISTS t3 USING m1",
            expected_verdict: Err("near \"EXISTS\": syntax error"),
        },
        VerdictTestCase {
            description: "a transaction name as a gap, SAVEPOINT and RELEASE as trees",
            sql: "BEGIN TRANSACTION tx; SAVEPOINT s1; RELEASE s1",
            expected_verdict: Ok(&["transaction_name"]),
        },
        VerdictTestCase {
            description: "an unknown table option after a check SQLite does not class as syntax as a gap",
            sql: "CREATE TABLE t9 (a DEFAULT 1 AS (1)) x",
            expected_verdict: Ok(&["table_option"]),
        },
        VerdictTestCase {
            description: "a syntax error SQLite never reads after a check it does not class as syntax",
            sql: "CREATE TABLE t9 (a DEFAULT 1 AS (1)) x y",
            expected_verdict: Ok(&["table_option", "after_check_error"]),
        },
        VerdictTestCase {
            description: "a column after a table constraint",
            sql: "CREATE TABLE t9 (a, PRIMARY KEY (a), b)",
            expected_verdict: Err("near \"b\": syntax error"),
        },
        VerdictTestCase {
            description: "an unknown table option, as written",
            sql: "CREATE TABLE t9 (a) WITHOUT \"rowid\"",
            expected_verdict: Err("unknown table option: \"rowid\""),
        },
        VerdictTestCase {
            description: "NULLS in a column's PRIMARY KEY",
            sql: "CREATE TABLE t9 (a INTEGER PRIMARY KEY NULLS FIRST)",
            expected_verdict: Err("near \"NULLS\": syntax error"),
        },
        VerdictTestCase {
            description: "AUTOINCREMENT on a column that is not INTEGER",
            sql: "CREATE TABLE t9 (a TEXT PRIMARY KEY AUTOINCREMENT)",
            expected_verdict: Err("AUTOINCREMENT is only allowed on an INTEGER PRIMARY KEY"),
        },
        VerdictTestCase {
            description: "a duplicate column, compared without case",
            sql: "CREATE TABLE t9 (a, A)",
            expected_verdict: Err("duplicate column name: A"),
        },
        VerdictTestCase {
            description: "a STRICT table's column without a type",
            sql: "CREATE TABLE t9 (a) STRICT",
            expected_verdict: Err("missing datatype for t9.a"),
        },
        VerdictTestCase {
            description: "a CHECK naming no column",
            sql: "CREATE TABLE t9 (a INT, CHECK (x))",
            expected_verdict: Err("no such column: x"),
        },
        VerdictTestCase {
            description: "a DEFAULT that is not constant",
            sql: "CREATE TABLE t9 (a DEFAULT (b))",
            expected_verdict: Err("default value of column [a] is not constant"),
        },
        VerdictTestCase {
            description: "GENERATED read as a generated column's kind",
            sql: "CREATE TABLE t9 (b AS (1) GENERATED ALWAYS AS (2))",
            expected_verdict: Err("near \"ALWAYS\": syntax error"),
        },
        VerdictTestCase {
            description: "a temporary table in main",
            sql: "CREATE TEMP TABLE main.t9 (a)",
            expected_verdict: Err("temporary table name must be unqualified"),
        },
        VerdictTestCase {
            description: "a WITHOUT ROWID table without a PRIMARY KEY",
            sql: "CREATE TABLE t9 (a) WITHOUT ROWID",
            expected_verdict: Err("PRIMARY KEY missing on table t9"),
        },
        VerdictTestCase {
            description: "a second deferral in a table's FOREIGN KEY",
            sql: "CREATE TABLE t9 (a INT, FOREIGN KEY (a) REFERENCES t1 DEFERRABLE DEFERRABLE)",
            expected_verdict: Err("near \"DEFERRABLE\": syntax error"),
        },
        VerdictTestCase {
            description: "an expression in a PRIMARY KEY",
            sql: "CREATE TABLE t9 (a, b, PRIMARY KEY (a + b))",
            expected_verdict: Err("expressions prohibited in PRIMARY KEY and UNIQUE constraints"),
        },
        VerdictTestCase {
            description: "a table of generated columns alone",
            sql: "CREATE TABLE t9 (a AS (1))",
            expected_verdict: Err("must have at least one non-generated column"),
        },
        VerdictTestCase {
            description: "an index without keys",
            sql: "CREATE INDEX i2 ON t1 ( )",
            expected_verdict: Err("near \")\": syntax error"),
        },
        VerdictTestCase {
            description: "a view with an empty column list",
            sql: "CREATE VIEW v2 ( ) AS SELECT 1",
            expected_verdict: Err("near \")\": syntax error"),
        },
        VerdictTestCase {
            description: "DROP TABLE cut off after IF",
            sql: "DROP TABLE if",
            expected_verdict: Err(INCOMPLETE_INPUT),
        },
        VerdictTestCase {
            description: "RENAME COLUMN without the column",
            sql: "ALTER TABLE t1 RENAME COLUMN TO c2",
            expected_verdict: Err("near \"TO\": syntax error"),
        },
        VerdictTestCase {
            description: "an upsert read as a join's ON",
            sql: "INSERT INTO t1 SELECT * FROM t2 ON CONFLICT DO NOTHING",
            expected_verdict: Err("near \"DO\": syntax error"),
        },
        VerdictTestCase {
            description: "an upsert after DEFAULT VALUES",
            sql: "INSERT INTO t1 DEFAULT VALUES ON CONFLICT DO NOTHING",
            expected_verdict: Err("near \"ON\": syntax error"),
        },
        VerdictTestCase {
            description: "an upsert after one without a target",
            sql: "INSERT INTO t1 VALUES (1, 2) ON CONFLICT DO NOTHING ON CONFLICT DO NOTHING",
            expected_verdict: Err("near \"ON\": syntax error"),
        },
        VerdictTestCase {
            description: "ORDER BY on UPDATE, which the build leaves out",
            sql: "UPDATE t1 SET c1 = 1 ORDER BY c1",
            expected_verdict: Err("near \"ORDER\": syntax error"),
        },
        VerdictTestCase {
            description: "a row assignment of the wrong width",
            sql: "UPDATE t1 SET (c1, c2) = (1)",
            expected_verdict: Err("2 columns assigned 1 values"),
        },
        VerdictTestCase {
            description: "a sub-select assignment of the wrong width, which SQLite refuses only when it codes it",
            sql: "UPDATE t1 SET (c1) = (SELECT 1, 2)",
            expected_verdict: Ok(&[]),
        },
        VerdictTestCase {
            description: "an UPDATE alias without AS",
            sql: "UPDATE t1 x SET c1 = 1",
            expected_verdict: Err("near \"x\": syntax error"),
        },
        VerdictTestCase {
            description: "LIMIT on DELETE, which the build leaves out",
            sql: "DELETE FROM t1 LIMIT 1",
            expected_verdict: Err("near \"LIMIT\": syntax error"),
        },
        VerdictTestCase {
            description: "ORDER BY after DELETE's RETURNING",
            sql: "DELETE FROM t1 RETURNING c1 ORDER BY c1",
            expected_verdict: Err("near \"ORDER\": syntax error"),
        },
        VerdictTestCase {
            description: "ROLLBACK TO without the savepoint's name",
            sql: "ROLLBACK TO savepoint",
            expected_verdict: Err(INCOMPLETE_INPUT),
        },
        VerdictTestCase {
            description: "two transaction kinds",
            sql: "BEGIN DEFERRED IMMEDIATE",
            expected_verdict: Err("near \"IMMEDIATE\": syntax error"),
        },
        VerdictTestCase {
            description: "a PRAGMA value with digit separators",
            sql: "PRAGMA x = 1_000",
            expected_verdict: Err("near \"1_000\": syntax error"),
        },
        VerdictTestCase {
            description: "a signed string as a PRAGMA value",
            sql: "PRAGMA x = -'a'",
            expected_verdict: Err("near \"'a'\": syntax error"),
        },
    ];
    for test_case in test_cases {
        let verdict: Result<Vec<&str>, String> = parse(test_case.sql)
            .map(|parsed| parsed.gaps.iter().map(|gap| gap.construct).collect())
            .map_err(|error| error.message);
        assert_eq!(
            verdict,
            test_case
                .expected_verdict
                .map(<[&str]>::to_vec)
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_statements_other_than_queries_when_parsing_then_their_trees_hold_each_clause() {
    let table: &str = "CREATE TEMP TABLE t9 (a INTEGER PRIMARY KEY DESC ON CONFLICT FAIL, b TEXT CONSTRAINT nn NOT NULL DEFAULT 'x' COLLATE NOCASE, c REFERENCES t1 (c1) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED, d AS (a + 1) STORED, CONSTRAINT k UNIQUE (b, c) ON CONFLICT IGNORE, CHECK (a > 0), FOREIGN KEY (c) REFERENCES t2 (c1)) WITHOUT ROWID";
    let upsert: &str = "WITH w AS (SELECT 1) INSERT OR IGNORE INTO t1 AS x (c1, c2) VALUES (1, 2) ON CONFLICT (c1) DO UPDATE SET c2 = excluded.c2 WHERE c2 > 0 RETURNING *";
    let test_cases = [
        FieldTestCase {
            description: "TEMP kept as the table's spelling",
            sql: table,
            pointer: "/0/create_table/temporary_spelling",
            expected_json: "\"TEMP\"",
        },
        FieldTestCase {
            description: "a column PRIMARY KEY's order",
            sql: table,
            pointer: "/0/create_table/columns/0/primary_key_order",
            expected_json: "\"Desc\"",
        },
        FieldTestCase {
            description: "a constraint's conflict clause, by the constraint it follows",
            sql: table,
            pointer: "/0/create_table/columns/0/constraint_modifiers/0/1/on_conflict",
            expected_json: "\"FAIL\"",
        },
        FieldTestCase {
            description: "a column constraint's name, by the constraint it names",
            sql: table,
            pointer: "/0/create_table/columns/1/constraint_names/0/1/name",
            expected_json: "\"nn\"",
        },
        FieldTestCase {
            description: "the order of a column's constraints",
            sql: table,
            pointer: "/0/create_table/columns/1/constraint_order",
            expected_json: r#"["NotNull", "Default", "Collate"]"#,
        },
        FieldTestCase {
            description: "a foreign key's action",
            sql: table,
            pointer: "/0/create_table/columns/2/constraints/0/References/on_delete",
            expected_json: "\"Cascade\"",
        },
        FieldTestCase {
            description: "a column foreign key's deferral",
            sql: table,
            pointer: "/0/create_table/columns/2/constraint_modifiers/0/1/initially_deferred",
            expected_json: "true",
        },
        FieldTestCase {
            description: "STORED kept apart from VIRTUAL",
            sql: table,
            pointer: "/0/create_table/columns/3/constraints/0/ComputedColumn/persistence_kind",
            expected_json: "\"STORED\"",
        },
        FieldTestCase {
            description: "a table UNIQUE's conflict clause",
            sql: table,
            pointer: "/0/create_table/constraints/0/Unique/modifiers/on_conflict",
            expected_json: "\"IGNORE\"",
        },
        FieldTestCase {
            description: "WITHOUT ROWID as its own table option",
            sql: table,
            pointer: "/0/create_table/without_rowid",
            expected_json: "true",
        },
        FieldTestCase {
            description: "STRICT as its own table option",
            sql: "CREATE TABLE t9 (a INT) STRICT",
            pointer: "/0/create_table/strict",
            expected_json: "true",
        },
        FieldTestCase {
            description: "GENERATED ALWAYS out of the type, onto the generated column",
            sql: "CREATE TABLE t9 (a INT GENERATED ALWAYS AS (1) VIRTUAL, b)",
            pointer: "/0/create_table/columns/0/constraints/0/ComputedColumn/generated_always",
            expected_json: "true",
        },
        FieldTestCase {
            description: "the type left once GENERATED ALWAYS is out of it",
            sql: "CREATE TABLE t9 (a INT GENERATED ALWAYS AS (1) VIRTUAL, b)",
            pointer: "/0/create_table/columns/0/data_type/data_type",
            expected_json: "\"int\"",
        },
        FieldTestCase {
            description: "CREATE TABLE's query",
            sql: "CREATE TABLE t9 AS SELECT 1",
            pointer: "/0/create_table/as_select/select/expressions/0/literal/value",
            expected_json: "\"1\"",
        },
        FieldTestCase {
            description: "an index key's order",
            sql: "CREATE UNIQUE INDEX i9 ON t1 (c1 COLLATE NOCASE DESC, c2) WHERE c1 > 0",
            pointer: "/0/create_index/key_parts/0/desc",
            expected_json: "true",
        },
        FieldTestCase {
            description: "a view's column names",
            sql: "CREATE TEMP VIEW v9 (x) AS SELECT 1",
            pointer: "/0/create_view/columns/0/name/name",
            expected_json: "\"x\"",
        },
        FieldTestCase {
            description: "DROP TABLE's schema",
            sql: "DROP TABLE IF EXISTS main.t1",
            pointer: "/0/drop_table/names/0/schema/name",
            expected_json: "\"main\"",
        },
        FieldTestCase {
            description: "DROP INDEX's IF EXISTS",
            sql: "DROP INDEX IF EXISTS i1",
            pointer: "/0/drop_index/if_exists",
            expected_json: "true",
        },
        FieldTestCase {
            description: "DROP VIEW's name",
            sql: "DROP VIEW v1",
            pointer: "/0/drop_view/name/name/name",
            expected_json: "\"v1\"",
        },
        FieldTestCase {
            description: "RENAME TO's new name",
            sql: "ALTER TABLE t1 RENAME TO t3",
            pointer: "/0/alter_table/actions/0/RenameTable/name/name",
            expected_json: "\"t3\"",
        },
        FieldTestCase {
            description: "ADD's COLUMN keyword",
            sql: "ALTER TABLE t1 ADD COLUMN c3 INTEGER",
            pointer: "/0/alter_table/actions/0/AddColumn/column_keyword",
            expected_json: "true",
        },
        FieldTestCase {
            description: "ALTER COLUMN's action",
            sql: "ALTER TABLE t1 ALTER c1 DROP NOT NULL",
            pointer: "/0/alter_table/actions/0/AlterColumn/action",
            expected_json: "\"DropNotNull\"",
        },
        FieldTestCase {
            description: "ADD CHECK's conflict clause",
            sql: "ALTER TABLE t1 ADD CHECK (c1 > 0) ON CONFLICT ABORT",
            pointer: "/0/alter_table/actions/0/AddConstraint/Check/modifiers/on_conflict",
            expected_json: "\"ABORT\"",
        },
        FieldTestCase {
            description: "INSERT OR's action",
            sql: upsert,
            pointer: "/0/insert/conflict_action",
            expected_json: "\"IGNORE\"",
        },
        FieldTestCase {
            description: "an upsert's DO UPDATE WHERE",
            sql: upsert,
            pointer: "/0/insert/on_conflict/on_conflict/where_/gt/left/column/name/name",
            expected_json: "\"c2\"",
        },
        FieldTestCase {
            description: "INSERT's CTE",
            sql: upsert,
            pointer: "/0/insert/with/ctes/0/alias/name",
            expected_json: "\"w\"",
        },
        FieldTestCase {
            description: "REPLACE kept apart from INSERT OR REPLACE",
            sql: "REPLACE INTO t1 DEFAULT VALUES",
            pointer: "/0/insert/is_replace",
            expected_json: "true",
        },
        FieldTestCase {
            description: "a row assignment split into its columns",
            sql: "UPDATE t1 SET (c2, c1) = (2, 3) FROM t2",
            pointer: "/0/update/set/1/0/name",
            expected_json: "\"c1\"",
        },
        FieldTestCase {
            description: "UPDATE's FROM",
            sql: "UPDATE t1 SET (c2, c1) = (2, 3) FROM t2",
            pointer: "/0/update/from_clause/expressions/0/table/name/name",
            expected_json: "\"t2\"",
        },
        FieldTestCase {
            description: "a DELETE alias on the statement",
            sql: "DELETE FROM t1 AS x WHERE c1 = 1 RETURNING c2",
            pointer: "/0/delete/alias/name",
            expected_json: "\"x\"",
        },
        FieldTestCase {
            description: "BEGIN's kind",
            sql: "BEGIN IMMEDIATE TRANSACTION",
            pointer: "/0/transaction/behavior",
            expected_json: "\"IMMEDIATE\"",
        },
        FieldTestCase {
            description: "ROLLBACK TO's savepoint",
            sql: "ROLLBACK TO SAVEPOINT s1",
            pointer: "/0/rollback/savepoint/identifier/name",
            expected_json: "\"s1\"",
        },
        FieldTestCase {
            description: "INDEXED BY's index, on the aliased table",
            sql: "SELECT 1 FROM t1 AS a INDEXED BY i1",
            pointer: "/0/select/from/expressions/0/table/indexed_by/name",
            expected_json: "\"i1\"",
        },
        FieldTestCase {
            description: "NOT INDEXED on a DELETE target",
            sql: "DELETE FROM t1 NOT INDEXED",
            pointer: "/0/delete/table/not_indexed",
            expected_json: "true",
        },
        FieldTestCase {
            description: "the schema of a table IN tests, written without parentheses",
            sql: "SELECT 1 NOT IN main.t1",
            pointer: "/0/select/expressions/0/in/query/table/schema/name",
            expected_json: "\"main\"",
        },
        FieldTestCase {
            description: "a table function IN tests, as unparenthesized",
            sql: "SELECT 1 IN json_each(1)",
            pointer: "/0/select/expressions/0/in/is_field",
            expected_json: "true",
        },
        FieldTestCase {
            description: "a Tcl parameter's whole name",
            sql: "SELECT $a::b(c)",
            pointer: "/0/select/expressions/0/parameter/name",
            expected_json: "\"a::b(c)\"",
        },
        FieldTestCase {
            description: "RELEASE's SAVEPOINT, kept in its kind",
            sql: "RELEASE SAVEPOINT s1",
            pointer: "/0/utility_statement/kind",
            expected_json: "\"RELEASE SAVEPOINT\"",
        },
        FieldTestCase {
            description: "VACUUM's target file, in its INTO",
            sql: "VACUUM main INTO 'f'",
            pointer: "/0/utility_statement/into/literal/value",
            expected_json: "\"f\"",
        },
        FieldTestCase {
            description: "EXPLAIN QUERY PLAN's statement",
            sql: "EXPLAIN QUERY PLAN SELECT 1",
            pointer: "/0/utility_statement/kind",
            expected_json: "\"EXPLAIN QUERY PLAN\"",
        },
        FieldTestCase {
            description: "a virtual table's module arguments, each as its text",
            sql: "CREATE VIRTUAL TABLE IF NOT EXISTS t3 USING m1(a (b, c) d, , 'x')",
            pointer: "/0/create_virtual_table/arguments",
            expected_json: r#"["a (b, c) d", "", "'x'"]"#,
        },
        FieldTestCase {
            description: "a virtual table's IF NOT EXISTS",
            sql: "CREATE VIRTUAL TABLE IF NOT EXISTS t3 USING m1",
            pointer: "/0/create_virtual_table/if_not_exists",
            expected_json: "true",
        },
        FieldTestCase {
            description: "UPDATE OR's resolution",
            sql: "UPDATE OR ROLLBACK t1 SET c1 = 1",
            pointer: "/0/update/conflict_action",
            expected_json: "\"ROLLBACK\"",
        },
        FieldTestCase {
            description: "the upsert clauses after the first, in order",
            sql: "INSERT INTO t1 VALUES (1, 2) ON CONFLICT (c1) DO NOTHING ON CONFLICT (c2) DO NOTHING ON CONFLICT DO NOTHING",
            pointer: "/0/insert/on_conflict_chain/1/on_conflict/conflict_keys",
            expected_json: "null",
        },
        FieldTestCase {
            description: "the second upsert's conflict target",
            sql: "INSERT INTO t1 VALUES (1, 2) ON CONFLICT (c1) DO NOTHING ON CONFLICT (c2) DO NOTHING ON CONFLICT DO NOTHING",
            pointer: "/0/insert/on_conflict_chain/0/on_conflict/conflict_keys/tuple/expressions/0/ordered/this/column/name/name",
            expected_json: "\"c2\"",
        },
        FieldTestCase {
            description: "an index name's schema",
            sql: "CREATE INDEX main.i9 ON t1 (c1)",
            pointer: "/0/create_index/schema/name",
            expected_json: "\"main\"",
        },
        FieldTestCase {
            description: "a table PRIMARY KEY's AUTOINCREMENT",
            sql: "CREATE TABLE t9 (a INTEGER, PRIMARY KEY (a AUTOINCREMENT))",
            pointer: "/0/create_table/constraints/0/PrimaryKey/autoincrement",
            expected_json: "true",
        },
        FieldTestCase {
            description: "SET NOT NULL's conflict resolution",
            sql: "ALTER TABLE t1 ALTER c1 SET NOT NULL ON CONFLICT FAIL",
            pointer: "/0/alter_table/actions/0/AlterColumn/action/SetNotNullOnConflict",
            expected_json: "\"FAIL\"",
        },
        FieldTestCase {
            description: "a temporary trigger's TEMP spelling",
            sql: "CREATE TEMP TRIGGER r1 DELETE ON main . t1 BEGIN SELECT 1 ; END",
            pointer: "/0/create_trigger/temporary_spelling",
            expected_json: "\"TEMP\"",
        },
        FieldTestCase {
            description: "a trigger written TEMPORARY, as temporary",
            sql: "CREATE TEMPORARY TRIGGER r1 DELETE ON t1 BEGIN SELECT 1 ; END",
            pointer: "/0/create_trigger/temporary",
            expected_json: "true",
        },
        FieldTestCase {
            description: "a trigger's IF NOT EXISTS",
            sql: "CREATE TRIGGER IF NOT EXISTS main . r2 DELETE ON t1 BEGIN SELECT 1 ; END",
            pointer: "/0/create_trigger/if_not_exists",
            expected_json: "true",
        },
        FieldTestCase {
            description: "a trigger name's schema",
            sql: "CREATE TRIGGER IF NOT EXISTS main . r2 DELETE ON t1 BEGIN SELECT 1 ; END",
            pointer: "/0/create_trigger/schema/name",
            expected_json: "\"main\"",
        },
        FieldTestCase {
            description: "a trigger written without its timing",
            sql: "CREATE TRIGGER r2 DELETE ON t1 BEGIN SELECT 1 ; END",
            pointer: "/0/create_trigger/timing_omitted",
            expected_json: "true",
        },
        FieldTestCase {
            description: "an UPDATE OF trigger's columns",
            sql: "CREATE TRIGGER r2 AFTER UPDATE OF c1, c2 ON t1 BEGIN SELECT 1 ; END",
            pointer: "/0/create_trigger/events/0/Update/1/name",
            expected_json: "\"c2\"",
        },
        FieldTestCase {
            description: "a trigger program's second statement",
            sql: "CREATE TRIGGER r2 DELETE ON t1 BEGIN SELECT 1 ; DELETE FROM t2 ; END",
            pointer: "/0/create_trigger/body/Statements/1/delete/table/name/name",
            expected_json: "\"t2\"",
        },
        FieldTestCase {
            description: "RAISE's kind and message",
            sql: "CREATE TRIGGER r2 AFTER INSERT ON t1 BEGIN SELECT RAISE ( ABORT , 'x' ) ; END",
            pointer: "/0/create_trigger/body/Statements/0/select/expressions/0/raise",
            expected_json: r#"{"action": "ABORT", "message": {"literal": {"literal_type": "string", "value": "x"}}}"#,
        },
        FieldTestCase {
            description: "a dropped trigger's schema",
            sql: "DROP TRIGGER IF EXISTS main . r1",
            pointer: "/0/drop_trigger/schema/name",
            expected_json: "\"main\"",
        },
        FieldTestCase {
            description: "a PRAGMA's signed value",
            sql: "PRAGMA main.cache_size = -2000",
            pointer: "/0/pragma/value/neg/this/literal/value",
            expected_json: "\"2000\"",
        },
    ];
    for test_case in test_cases {
        let parsed = parse(test_case.sql).expect(test_case.description);
        let tree: Value = serde_json::to_value(&parsed.statements).expect(test_case.description);
        assert_eq!(
            tree.pointer(test_case.pointer),
            Some(&serde_json::from_str::<Value>(test_case.expected_json).expect("JSON")),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_two_spellings_when_parsing_then_the_trees_differ_where_their_meanings_may() {
    let test_cases = [
        FoldTestCase {
            description: "a window keeps the base window it extends",
            written: "SELECT 1 FROM t1 WINDOW w2 AS ( ) , w1 AS ( w2 )",
            other: "SELECT 1 FROM t1 WINDOW w2 AS ( ) , w1 AS ( )",
            expected_same: false,
        },
        FoldTestCase {
            description: "a window keeps which base it extends",
            written: "SELECT 1 FROM t1 WINDOW w2 AS ( ) , w3 AS ( ) , w1 AS ( w2 )",
            other: "SELECT 1 FROM t1 WINDOW w2 AS ( ) , w3 AS ( ) , w1 AS ( w3 )",
            expected_same: false,
        },
        FoldTestCase {
            description: "a window keeps its base before ORDER BY",
            written: "SELECT 1 FROM t1 WINDOW w2 AS ( ) , w1 AS ( w2 ORDER BY c1 )",
            other: "SELECT 1 FROM t1 WINDOW w2 AS ( ) , w1 AS ( ORDER BY c1 )",
            expected_same: false,
        },
        FoldTestCase {
            description: "OVER ( w2 ) is not OVER w2, whose frame it takes",
            written: "SELECT count ( * ) OVER ( w2 ) FROM t1 WINDOW w2 AS ( )",
            other: "SELECT count ( * ) OVER w2 FROM t1 WINDOW w2 AS ( )",
            expected_same: false,
        },
        FoldTestCase {
            description: "a column keeps DOUBLE as declared",
            written: "CREATE TABLE t1 ( c1 DOUBLE )",
            other: "CREATE TABLE t1 ( c1 DOUBLE PRECISION )",
            expected_same: false,
        },
        FoldTestCase {
            description: "a column keeps DECIMAL as declared",
            written: "CREATE TABLE t1 ( c1 DECIMAL )",
            other: "CREATE TABLE t1 ( c1 NUMERIC )",
            expected_same: false,
        },
        FoldTestCase {
            description: "a column keeps CHAR as declared",
            written: "CREATE TABLE t1 ( c1 CHAR ( 20 ) )",
            other: "CREATE TABLE t1 ( c1 CHARACTER ( 20 ) )",
            expected_same: false,
        },
        FoldTestCase {
            description: "an added column keeps DOUBLE as declared",
            written: "ALTER TABLE t1 ADD COLUMN c1 DOUBLE",
            other: "ALTER TABLE t1 ADD COLUMN c1 DOUBLE PRECISION",
            expected_same: false,
        },
        FoldTestCase {
            description: "an added column keeps DECIMAL as declared",
            written: "ALTER TABLE t1 ADD c1 DECIMAL ( 5 , 2 )",
            other: "ALTER TABLE t1 ADD c1 NUMERIC ( 5 , 2 )",
            expected_same: false,
        },
        FoldTestCase {
            description: "INT and INTEGER stay apart in a column",
            written: "CREATE TABLE t1 ( c1 INT )",
            other: "CREATE TABLE t1 ( c1 INTEGER )",
            expected_same: false,
        },
        FoldTestCase {
            description: "OVER keeps a window name's quotes, which name another window",
            written: "SELECT count ( * ) OVER ( \"w1\" ) FROM t1",
            other: "SELECT count ( * ) OVER ( w1 ) FROM t1",
            expected_same: false,
        },
        FoldTestCase {
            description: "a bare OVER name keeps its quote style",
            written: "SELECT count ( * ) OVER \"w1\" FROM t1",
            other: "SELECT count ( * ) OVER 'w1' FROM t1",
            expected_same: false,
        },
        FoldTestCase {
            description: "a WINDOW name keeps its quotes",
            written: "SELECT 1 FROM t1 WINDOW \"w1\" AS ( )",
            other: "SELECT 1 FROM t1 WINDOW w1 AS ( )",
            expected_same: false,
        },
        FoldTestCase {
            description: "a base window keeps its quote style",
            written: "SELECT 1 FROM t1 WINDOW 'w2' AS ( ) , w1 AS ( 'w2' )",
            other: "SELECT 1 FROM t1 WINDOW \"w2\" AS ( ) , w1 AS ( \"w2\" )",
            expected_same: false,
        },
        FoldTestCase {
            description: "a column keeps the case of a type SQLite stores as written",
            written: "CREATE TABLE t1 ( c1 bigint )",
            other: "CREATE TABLE t1 ( c1 BIGINT )",
            expected_same: false,
        },
        FoldTestCase {
            description: "a column keeps the spacing of a type SQLite stores as written",
            written: "CREATE TABLE t1 ( c1 VARCHAR(10) )",
            other: "CREATE TABLE t1 ( c1 varchar( 10 ) )",
            expected_same: false,
        },
        FoldTestCase {
            description: "a column keeps the case of a standard name with a length",
            written: "CREATE TABLE t1 ( c1 int ( 10 ) )",
            other: "CREATE TABLE t1 ( c1 INT ( 10 ) )",
            expected_same: false,
        },
        FoldTestCase {
            description: "an added column keeps the case of a type SQLite stores as written",
            written: "ALTER TABLE t1 ADD COLUMN c1 boolean",
            other: "ALTER TABLE t1 ADD COLUMN c1 BOOLEAN",
            expected_same: false,
        },
        FoldTestCase {
            description: "a standard name in any case is stored in upper case",
            written: "CREATE TABLE t1 ( c1 int )",
            other: "CREATE TABLE t1 ( c1 INT )",
            expected_same: true,
        },
        FoldTestCase {
            description: "a quoted standard name is stored without its quotes",
            written: "CREATE TABLE t1 ( c1 [Text] )",
            other: "CREATE TABLE t1 ( c1 TEXT )",
            expected_same: true,
        },
        FoldTestCase {
            description: "any other quoted type is stored without its quotes",
            written: "CREATE TABLE t1 ( c1 \"bigint\" )",
            other: "CREATE TABLE t1 ( c1 bigint )",
            expected_same: true,
        },
        FoldTestCase {
            description: "a CAST may fold DOUBLE and DOUBLE PRECISION, which share an affinity",
            written: "SELECT CAST ( 1 AS DOUBLE )",
            other: "SELECT CAST ( 1 AS DOUBLE PRECISION )",
            expected_same: true,
        },
        FoldTestCase {
            description: "a CAST may fold DECIMAL and NUMERIC",
            written: "SELECT CAST ( 1 AS DECIMAL )",
            other: "SELECT CAST ( 1 AS NUMERIC )",
            expected_same: true,
        },
    ];
    for test_case in test_cases {
        let written_tree: Value = written(
            serde_json::to_value(
                parse(test_case.written)
                    .expect(test_case.written)
                    .statements,
            )
            .expect("JSON"),
        );
        let other_tree: Value = written(
            serde_json::to_value(parse(test_case.other).expect(test_case.other).statements)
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

//! SQLite effect statements converted to DuckDB, and the ones refused.

use crate::sqlite::analysis::main::analyze_effect::analyze_effect;
use crate::sqlite::conversion::tests::test_types::EffectTestCase;

#[test]
fn given_sqlite_effect_statements_when_converted_then_duckdb_runs_them_alike_or_they_are_refused() {
    let test_cases = [
        EffectTestCase {
            description: "BEGIN in any locking mode, END and ROLLBACK keep one connection's transaction",
            setup: &[],
            statements: &[
                "BEGIN IMMEDIATE TRANSACTION",
                "END TRANSACTION",
                "BEGIN",
                "ROLLBACK",
            ],
            expected_statements: &[
                "BEGIN TRANSACTION",
                "COMMIT",
                "BEGIN TRANSACTION",
                "ROLLBACK",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "rolling back to a savepoint, which DuckDB lacks, is refused",
            setup: &[],
            statements: &["BEGIN", "ROLLBACK TO SAVEPOINT s"],
            expected_statements: &[],
            expected_refusal: "no savepoints",
        },
        EffectTestCase {
            description: "turning on foreign-key enforcement, which conversion assumes off, is refused loudly",
            setup: &[],
            statements: &["PRAGMA foreign_keys = ON"],
            expected_statements: &[],
            expected_refusal: "PRAGMA foreign_keys = ON",
        },
        EffectTestCase {
            description: "a pragma in the setup refuses the case too",
            setup: &["PRAGMA foreign_keys = 1"],
            statements: &["BEGIN"],
            expected_statements: &[],
            expected_refusal: "PRAGMA foreign_keys = ON",
        },
        EffectTestCase {
            description: "columns take the DuckDB type of their affinity, and a literal is folded by it",
            setup: &["CREATE TABLE t (a INT, b VARCHAR(10), c REAL)"],
            statements: &["INSERT INTO t VALUES ('7', 8, 3), (2.0, 2.5, '4')"],
            expected_statements: &[
                "INSERT INTO \"t\" VALUES (7, '8', CAST(3.0 AS DOUBLE)), (2, '2.5', CAST(4.0 AS DOUBLE))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a literal the column's affinity leaves in another class is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &["INSERT INTO t VALUES ('x', 'y')"],
            expected_statements: &[],
            expected_refusal: "stores this value in a class conversion does not write",
        },
        EffectTestCase {
            description: "an expression of another class than its column's affinity is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &["UPDATE t SET b = a + 1"],
            expected_statements: &[],
            expected_refusal: "applies TEXT affinity to a INTEGER value",
        },
        EffectTestCase {
            description: "a column without a type, whose values keep their own classes, is refused",
            setup: &["CREATE TABLE t (a, b TEXT)"],
            statements: &[],
            expected_statements: &[],
            expected_refusal: "`no_type`",
        },
        EffectTestCase {
            description: "NOT NULL, DEFAULT, keys and CHECKs are written alike, REFERENCES dropped",
            setup: &["CREATE TABLE u (a INTEGER PRIMARY KEY, c TEXT)"],
            statements: &[
                "CREATE TABLE t (a INTEGER NOT NULL CHECK (a > 0) REFERENCES u (a), b TEXT DEFAULT 'd' UNIQUE, c REAL DEFAULT -1, CHECK (b <> 'z'))",
            ],
            expected_statements: &[
                "CREATE TABLE \"t\" (\"a\" BIGINT NOT NULL CHECK (\"a\" > 0), \"b\" VARCHAR DEFAULT 'd' UNIQUE, \"c\" DOUBLE DEFAULT CAST(-1.0 AS DOUBLE), CHECK (\"b\" <> 'z'))",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a STORED generated column is written VIRTUAL, STRICT and WITHOUT ROWID dropped",
            setup: &[],
            statements: &[
                "CREATE TEMP TABLE t (a INTEGER PRIMARY KEY, b INTEGER AS (a + 1) STORED) STRICT, WITHOUT ROWID",
            ],
            expected_statements: &[
                "CREATE TEMP TABLE \"t\" (\"a\" BIGINT PRIMARY KEY, \"b\" BIGINT GENERATED ALWAYS AS (\"a\" + 1) VIRTUAL)",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "AUTOINCREMENT is refused",
            setup: &["CREATE TABLE t (a INTEGER PRIMARY KEY AUTOINCREMENT, b TEXT)"],
            statements: &[],
            expected_statements: &[],
            expected_refusal: "auto_increment",
        },
        EffectTestCase {
            description: "a conflict clause other than ABORT, or IGNORE on the only key, is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT NOT NULL ON CONFLICT IGNORE)"],
            statements: &[],
            expected_statements: &[],
            expected_refusal: "ON CONFLICT IGNORE on this constraint",
        },
        EffectTestCase {
            description: "a key that skips conflicting rows writes INSERT OR IGNORE",
            setup: &["CREATE TABLE t (a INTEGER UNIQUE ON CONFLICT IGNORE, b TEXT)"],
            statements: &["INSERT INTO t VALUES (1, 'z')"],
            expected_statements: &["INSERT OR IGNORE INTO \"t\" VALUES (1, 'z')"],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a DEFAULT other than a literal is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT DEFAULT CURRENT_TIMESTAMP)"],
            statements: &[],
            expected_statements: &[],
            expected_refusal: "is no literal",
        },
        EffectTestCase {
            description: "a CHECK reading the clock is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT CHECK (b < CURRENT_DATE))"],
            statements: &[],
            expected_statements: &[],
            expected_refusal: "reads the clock",
        },
        EffectTestCase {
            description: "an insert leaving out or NULLing a primary key column is refused",
            setup: &["CREATE TABLE t (a INTEGER PRIMARY KEY, b TEXT)"],
            statements: &["INSERT INTO t (b) VALUES ('x')"],
            expected_statements: &[],
            expected_refusal: "primary key column `a`",
        },
        EffectTestCase {
            description: "INSERT with a column list, from a query and with DEFAULT VALUES",
            setup: &["CREATE TABLE t (a INTEGER DEFAULT 4, b TEXT)"],
            statements: &[
                "INSERT INTO t (b, a) VALUES ('w', 4)",
                "INSERT INTO main.t (a) SELECT a + 20 FROM t WHERE a < 3",
                "INSERT INTO t DEFAULT VALUES",
                "REPLACE INTO t VALUES (6, 'r')",
            ],
            expected_statements: &[
                "INSERT INTO \"t\" (\"b\", \"a\") VALUES ('w', 4)",
                "INSERT INTO \"t\" (\"a\") SELECT \"a\" + 20 AS \"a + 20\" FROM \"t\" WHERE \"a\" < 3",
                "INSERT INTO \"t\" DEFAULT VALUES",
                "INSERT INTO \"t\" VALUES (6, 'r')",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "REPLACE into a table with a key is refused",
            setup: &["CREATE TABLE t (a INTEGER PRIMARY KEY, b TEXT)"],
            statements: &["REPLACE INTO t VALUES (1, 'r')"],
            expected_statements: &[],
            expected_refusal: "REPLACE into a table with a key",
        },
        EffectTestCase {
            description: "RETURNING names every column of `*`, a column by itself and an expression by its alias",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &[
                "INSERT INTO t VALUES (1, 'x') RETURNING *",
                "UPDATE t SET a = a + 1 WHERE b = 'x' RETURNING a, a > 1 AS big",
                "DELETE FROM t RETURNING b AS c",
            ],
            expected_statements: &[
                "INSERT INTO \"t\" VALUES (1, 'x') RETURNING *",
                "UPDATE \"t\" SET \"a\" = \"a\" + 1 WHERE \"b\" = 'x' RETURNING \"a\", CAST(\"a\" > 1 AS BIGINT) AS \"big\"",
                "DELETE FROM \"t\" RETURNING \"b\" AS \"c\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an unaliased RETURNING expression, which SQLite names by its text, is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &["DELETE FROM t RETURNING a + 1"],
            expected_statements: &[],
            expected_refusal: "unaliased RETURNING expression",
        },
        EffectTestCase {
            description: "a subquery in RETURNING, which DuckDB rejects there, is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &[
                "INSERT INTO t VALUES (6, 'w') RETURNING a, (SELECT count(*) FROM t) AS n",
            ],
            expected_statements: &[],
            expected_refusal: "a subquery in RETURNING",
        },
        EffectTestCase {
            description: "RETURNING on an upsert is refused",
            setup: &["CREATE TABLE u (a INTEGER PRIMARY KEY, c TEXT)"],
            statements: &[
                "INSERT INTO u VALUES (1, 'z') ON CONFLICT (a) DO UPDATE SET c = excluded.c RETURNING c",
            ],
            expected_statements: &[],
            expected_refusal: "RETURNING on an upsert",
        },
        EffectTestCase {
            description: "two RETURNING columns of one name are refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &["DELETE FROM t RETURNING a, b AS A"],
            expected_statements: &[],
            expected_refusal: "two RETURNING columns named",
        },
        EffectTestCase {
            description: "an upsert on a key, reading the row it would insert as excluded",
            setup: &["CREATE TABLE u (a INTEGER PRIMARY KEY, c TEXT)"],
            statements: &[
                "INSERT INTO u VALUES (1, 'z') ON CONFLICT (a) DO UPDATE SET c = excluded.c",
                "INSERT INTO u VALUES (2, 'z') ON CONFLICT DO NOTHING",
            ],
            expected_statements: &[
                "INSERT INTO \"u\" VALUES (1, 'z') ON CONFLICT (\"a\") DO UPDATE SET \"c\" = \"excluded\".\"c\"",
                "INSERT INTO \"u\" VALUES (2, 'z') ON CONFLICT DO NOTHING",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "an upsert of several rows is refused, as SQLite resolves each row before the next",
            setup: &["CREATE TABLE u (a INTEGER PRIMARY KEY, c TEXT)"],
            statements: &[
                "INSERT INTO u VALUES (1, 'z'), (3, 'n') ON CONFLICT (a) DO UPDATE SET c = excluded.c",
            ],
            expected_statements: &[],
            expected_refusal: "other than one VALUES row",
        },
        EffectTestCase {
            description: "an upsert target that is no key is refused",
            setup: &["CREATE TABLE u (a INTEGER PRIMARY KEY, c TEXT)"],
            statements: &["INSERT INTO u VALUES (1, 'z') ON CONFLICT (c) DO NOTHING"],
            expected_statements: &[],
            expected_refusal: "names no key",
        },
        EffectTestCase {
            description: "UPDATE through an alias, and DELETE",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &[
                "UPDATE t AS x SET b = 'q', a = x.a * 2 WHERE x.a = 1",
                "DELETE FROM t WHERE b IS NULL",
            ],
            expected_statements: &[
                "UPDATE \"t\" AS \"x\" SET \"b\" = 'q', \"a\" = \"a\" * 2 WHERE \"a\" = 1",
                "DELETE FROM \"t\" WHERE \"b\" IS NULL",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "UPDATE assigning a key column, which SQLite checks row by row, is refused",
            setup: &["CREATE TABLE t (a INTEGER UNIQUE, b TEXT)"],
            statements: &["UPDATE t SET a = a + 1"],
            expected_statements: &[],
            expected_refusal: "a generated or key column",
        },
        EffectTestCase {
            description: "UPDATE ... FROM is refused",
            setup: &[
                "CREATE TABLE t (a INTEGER, b TEXT)",
                "CREATE TABLE s (a INTEGER)",
            ],
            statements: &["UPDATE t SET a = 1 FROM s"],
            expected_statements: &[],
            expected_refusal: "from_clause",
        },
        EffectTestCase {
            description: "a write a constraint may refuse inside a transaction, which DuckDB then aborts, is refused",
            setup: &["CREATE TABLE t (a INTEGER NOT NULL, b TEXT)"],
            statements: &["BEGIN", "INSERT INTO t (b) VALUES ('n')"],
            expected_statements: &[],
            expected_refusal: "inside a transaction",
        },
        EffectTestCase {
            description: "ALTER TABLE adds, drops and renames columns, renames the table and changes NOT NULL",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT, c TEXT)"],
            statements: &[
                "ALTER TABLE t ADD COLUMN d INTEGER DEFAULT 7",
                "ALTER TABLE t DROP c",
                "ALTER TABLE t RENAME b TO e",
                "ALTER TABLE t ALTER COLUMN a SET NOT NULL",
                "ALTER TABLE t ALTER COLUMN a DROP NOT NULL",
                "ALTER TABLE t RENAME TO s",
            ],
            expected_statements: &[
                "ALTER TABLE \"t\" ADD COLUMN \"d\" BIGINT DEFAULT 7",
                "ALTER TABLE \"t\" DROP COLUMN \"c\"",
                "ALTER TABLE \"t\" RENAME COLUMN \"b\" TO \"e\"",
                "ALTER TABLE \"t\" ALTER COLUMN \"a\" SET NOT NULL",
                "ALTER TABLE \"t\" ALTER COLUMN \"a\" DROP NOT NULL",
                "ALTER TABLE \"t\" RENAME TO \"s\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "SET NOT NULL where a row may hold NULL, which SQLite refuses with a bare constraint error, is refused",
            setup: &[
                "CREATE TABLE t (a INTEGER, b TEXT)",
                "INSERT INTO t VALUES (1, NULL)",
            ],
            statements: &["ALTER TABLE t ALTER COLUMN b SET NOT NULL"],
            expected_statements: &[],
            expected_refusal: "where a row may hold NULL",
        },
        EffectTestCase {
            description: "altering a table with an index, which DuckDB refuses, is refused",
            setup: &[
                "CREATE TABLE t (a INTEGER, b TEXT)",
                "CREATE INDEX i ON t (a)",
            ],
            statements: &["ALTER TABLE t DROP COLUMN b"],
            expected_statements: &[],
            expected_refusal: "has an index",
        },
        EffectTestCase {
            description: "dropping a column a foreign key names, which SQLite refuses, is refused",
            setup: &[
                "CREATE TABLE u (a INTEGER PRIMARY KEY, c TEXT)",
                "CREATE TABLE t (a INTEGER, b TEXT, FOREIGN KEY (a) REFERENCES u (a))",
            ],
            statements: &["ALTER TABLE t DROP COLUMN a"],
            expected_statements: &[],
            expected_refusal: "a foreign key",
        },
        EffectTestCase {
            description: "indexes keep their sort order, a unique one last as one that may fail",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &[
                "CREATE INDEX i ON t (a DESC, b)",
                "DROP INDEX IF EXISTS j",
                "CREATE UNIQUE INDEX IF NOT EXISTS k ON t (b)",
            ],
            expected_statements: &[
                "CREATE INDEX \"i\" ON \"t\" (\"a\" DESC, \"b\")",
                "DROP INDEX IF EXISTS \"j\"",
                "CREATE UNIQUE INDEX IF NOT EXISTS \"k\" ON \"t\" (\"b\")",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a partial index is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &["CREATE INDEX i ON t (a) WHERE a > 0"],
            expected_statements: &[],
            expected_refusal: "where_clause",
        },
        EffectTestCase {
            description: "a statement after a unique index that may fail on repeated keys is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &[
                "CREATE UNIQUE INDEX i ON t (a)",
                "INSERT INTO t VALUES (1, 'x')",
            ],
            expected_statements: &[],
            expected_refusal: "after one that may fail",
        },
        EffectTestCase {
            description: "views, CREATE TABLE AS and DROP, with IF [NOT] EXISTS",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &[
                "CREATE VIEW v (x, y) AS SELECT a, b FROM t",
                "CREATE TABLE IF NOT EXISTS t (z REAL)",
                "CREATE TABLE s AS SELECT a, b FROM t WHERE a > 1",
                "DROP VIEW v",
                "DROP TABLE IF EXISTS w",
                "DROP TABLE t",
            ],
            expected_statements: &[
                "CREATE VIEW \"v\" (\"x\", \"y\") AS SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\"",
                "CREATE TABLE IF NOT EXISTS \"t\" (\"z\" DOUBLE)",
                "CREATE TABLE \"s\" AS SELECT \"a\" AS \"a\", \"b\" AS \"b\" FROM \"t\" WHERE \"a\" > 1",
                "DROP VIEW \"v\"",
                "DROP TABLE IF EXISTS \"w\"",
                "DROP TABLE \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "CREATE TABLE AS of an expression, which SQLite declares without affinity, is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &["CREATE TABLE s AS SELECT a + 1 AS x FROM t"],
            expected_statements: &[],
            expected_refusal: "without the affinity conversion knows",
        },
        EffectTestCase {
            description: "dropping a table a view reads is refused",
            setup: &[
                "CREATE TABLE t (a INTEGER, b TEXT)",
                "CREATE VIEW v AS SELECT a FROM t",
            ],
            statements: &["DROP TABLE t"],
            expected_statements: &[],
            expected_refusal: "the view `v` reads `t`",
        },
        EffectTestCase {
            description: "a name already defined is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &["CREATE VIEW t AS SELECT 1 AS x"],
            expected_statements: &[],
            expected_refusal: "already defined",
        },
        EffectTestCase {
            description: "a column read through unary plus has no affinity, so a table made from it is refused",
            setup: &[
                "CREATE TABLE t (a INTEGER)",
                "CREATE TABLE s AS SELECT +a AS a FROM t",
            ],
            statements: &["INSERT INTO s VALUES ('5')"],
            expected_statements: &[],
            expected_refusal: "reads no INTEGER, REAL or TEXT column",
        },
        EffectTestCase {
            description: "a statement that may overflow inside a transaction, which DuckDB aborts and SQLite keeps open, is refused",
            setup: &["CREATE TABLE t (a INTEGER, b INTEGER)"],
            statements: &[
                "BEGIN",
                "INSERT INTO t VALUES (2, abs(-9223372036854775808))",
                "COMMIT",
            ],
            expected_statements: &[],
            expected_refusal: "may raise inside a transaction",
        },
        EffectTestCase {
            description: "an upsert that assigns NULL leaves the column possibly NULL, so SET NOT NULL is refused",
            setup: &[
                "CREATE TABLE u (a INTEGER PRIMARY KEY, c TEXT)",
                "INSERT INTO u VALUES (1, 'p')",
            ],
            statements: &[
                "INSERT INTO u VALUES (1, 'z') ON CONFLICT (a) DO UPDATE SET c = NULL",
                "ALTER TABLE u ALTER COLUMN c SET NOT NULL",
            ],
            expected_statements: &[],
            expected_refusal: "SET NOT NULL where a row may hold NULL",
        },
        EffectTestCase {
            description: "a declared collating sequence compares its column, the left column's first, and a COLLATE above both or on the column itself",
            setup: &[
                "CREATE TABLE t (a INTEGER, b TEXT COLLATE NOCASE, c TEXT COLLATE RTRIM, d TEXT)",
            ],
            statements: &[
                "DELETE FROM t WHERE b = 'X'",
                "DELETE FROM t WHERE d = b",
                "DELETE FROM t WHERE b = d",
                "UPDATE t SET a = 1 WHERE +c = 'p' COLLATE BINARY OR c IS 'p'",
                "DELETE FROM t WHERE b BETWEEN 'A' AND 'X'",
                "DELETE FROM t WHERE b COLLATE BINARY = 'X'",
            ],
            expected_statements: &[
                "DELETE FROM \"t\" WHERE translate(\"b\", 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz') = 'x'",
                "DELETE FROM \"t\" WHERE \"d\" = \"b\"",
                "DELETE FROM \"t\" WHERE translate(\"b\", 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz') = translate(\"d\", 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz')",
                "UPDATE \"t\" SET \"a\" = 1 WHERE (\"c\" = 'p') OR (rtrim(\"c\", ' ') IS NOT DISTINCT FROM 'p')",
                "DELETE FROM \"t\" WHERE (translate(\"b\", 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz') >= 'a') AND (translate(\"b\", 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz') <= 'x')",
                "DELETE FROM \"t\" WHERE \"b\" = 'X'",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a collated column read but beside a literal or column in a comparison is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT COLLATE NOCASE, d TEXT)"],
            statements: &["DELETE FROM t WHERE CAST(d AS TEXT) = b"],
            expected_statements: &[],
            expected_refusal: "collated column read",
        },
        EffectTestCase {
            description: "a collated column read by IN, which compares under its collating sequence, is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT COLLATE NOCASE)"],
            statements: &["DELETE FROM t WHERE b IN ('X')"],
            expected_statements: &[],
            expected_refusal: "collated column read",
        },
        EffectTestCase {
            description: "a key on a collated column, whose equal values SQLite finds by it, is refused",
            setup: &[],
            statements: &["CREATE TABLE t (a INTEGER, b TEXT COLLATE NOCASE UNIQUE)"],
            expected_statements: &[],
            expected_refusal: "key, CHECK or reference",
        },
        EffectTestCase {
            description: "a unique index on a collated column is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT COLLATE NOCASE)"],
            statements: &["CREATE UNIQUE INDEX i ON t (b)"],
            expected_statements: &[],
            expected_refusal: "REAL or collated",
        },
        EffectTestCase {
            description: "ADD CHECK raises where a row breaks it, then rebuilds the table with it",
            setup: &[
                "CREATE TABLE t (a INTEGER CHECK (a <> 9), b TEXT, CONSTRAINT k CHECK (b <> 'q'))",
            ],
            statements: &["ALTER TABLE t ADD CHECK (a > 0)"],
            expected_statements: &[
                "SELECT error('constraint rejected: constraint failed') FROM \"t\" WHERE NOT (\"a\" > 0); CREATE TABLE \"t__rebuilt\" (\"a\" BIGINT CHECK (\"a\" <> 9), \"b\" VARCHAR, CHECK (\"b\" <> 'q'), CHECK (\"a\" > 0)); INSERT INTO \"t__rebuilt\" SELECT * FROM \"t\"; DROP TABLE \"t\"; ALTER TABLE \"t__rebuilt\" RENAME TO \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP CONSTRAINT rebuilds the table without the named CHECK, a column's or the table's",
            setup: &[
                "CREATE TABLE t (a INTEGER CONSTRAINT p CHECK (a > 0), b TEXT, CONSTRAINT k CHECK (b <> 'q'))",
            ],
            statements: &[
                "ALTER TABLE t DROP CONSTRAINT P",
                "ALTER TABLE t DROP CONSTRAINT k",
            ],
            expected_statements: &[
                "CREATE TABLE \"t__rebuilt\" (\"a\" BIGINT, \"b\" VARCHAR, CHECK (\"b\" <> 'q')); INSERT INTO \"t__rebuilt\" SELECT * FROM \"t\"; DROP TABLE \"t\"; ALTER TABLE \"t__rebuilt\" RENAME TO \"t\"",
                "CREATE TABLE \"t__rebuilt\" (\"a\" BIGINT, \"b\" VARCHAR); INSERT INTO \"t__rebuilt\" SELECT * FROM \"t\"; DROP TABLE \"t\"; ALTER TABLE \"t__rebuilt\" RENAME TO \"t\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "DROP CONSTRAINT of a name no CHECK has is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT, CONSTRAINT q UNIQUE (b))"],
            statements: &["ALTER TABLE t DROP CONSTRAINT q"],
            expected_statements: &[],
            expected_refusal: "names no one CHECK",
        },
        EffectTestCase {
            description: "a rebuild after an ADD CHECK that may have failed is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT, CONSTRAINT k CHECK (b <> 'q'))"],
            statements: &[
                "ALTER TABLE t ADD CHECK (a > 0)",
                "ALTER TABLE t DROP CONSTRAINT k",
            ],
            expected_statements: &[],
            expected_refusal: "may have failed",
        },
        EffectTestCase {
            description: "ADD CHECK inside a transaction, which DuckDB aborts where it raises, is refused",
            setup: &["CREATE TABLE t (a INTEGER, b TEXT)"],
            statements: &["BEGIN", "ALTER TABLE t ADD CHECK (a > 0)"],
            expected_statements: &[],
            expected_refusal: "inside a transaction",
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
        let converted = analyze_effect((&setup, &statements), &[], &[]);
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

use crate::duckdb::conversion::tests::helpers::converted;
use crate::duckdb::conversion::tests::test_types::{
    EffectRefuseTestCase, EffectTestCase, RefuseTestCase,
};

#[test]
fn given_duckdb_ddl_and_dml_when_converted_then_each_statement_writes_the_same_rows_in_the_scratch_dataset()
 {
    let effect = converted(&["DELETE FROM t"], &["t"]).expect("the setup converts");
    assert_eq!(
        (effect.setup, effect.probes),
        (
            vec![
                "CREATE TABLE main.t (a INT64, b STRING)".to_owned(),
                "INSERT INTO main.t VALUES (1, 'x'), (2, 'y'), (3, NULL)".to_owned(),
                "CREATE TABLE main.u (a INT64, c STRING)".to_owned(),
                "INSERT INTO main.u VALUES (2, 'z'), (4, 'w')".to_owned(),
            ],
            vec!["SELECT * FROM main.t".to_owned()]
        )
    );
    let test_cases = [
        EffectTestCase {
            description: "DELETE without WHERE deletes every row",
            statements: &["DELETE FROM t"],
            probes: &["t"],
            expected_statements: &["DELETE FROM main.t WHERE TRUE"],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "DELETE with WHERE",
            statements: &["DELETE FROM t WHERE a > 1"],
            probes: &["t"],
            expected_statements: &["DELETE FROM main.t WHERE a > 1"],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "DELETE USING",
            statements: &["DELETE FROM t USING u WHERE t.a = u.a"],
            probes: &["t"],
            expected_statements: &[
                "DELETE FROM main.t AS t WHERE EXISTS (SELECT 1 FROM main.u AS u WHERE t.a = u.a)",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "UPDATE",
            statements: &[
                "UPDATE t SET b = 'q' WHERE a = 2",
                "UPDATE t SET a = a * 10",
            ],
            probes: &["t"],
            expected_statements: &[
                "UPDATE main.t SET b = 'q' WHERE a = 2",
                "UPDATE main.t SET a = WITH(v AS a * 10, IF(v NOT BETWEEN -2147483648 AND 2147483647, ERROR('Integer Overflow in INT32 multiplication'), v)) WHERE TRUE",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "UPDATE FROM",
            statements: &["UPDATE t SET b = u.c FROM u WHERE t.a = u.a"],
            probes: &["t"],
            expected_statements: &[
                "UPDATE main.t AS t SET b = u.c FROM main.u AS u WHERE t.a = u.a",
            ],
            expected_divergences: &["update_match_raise"],
        },
        EffectTestCase {
            description: "INSERT forms",
            statements: &[
                "INSERT INTO t VALUES (4, 'w')",
                "INSERT INTO t (b) VALUES ('v')",
                "INSERT INTO t SELECT a + 10, b FROM t",
                "INSERT INTO t BY NAME SELECT 'n' AS b, 5 AS a",
            ],
            probes: &["t"],
            expected_statements: &[
                "INSERT INTO main.t VALUES (4, 'w')",
                "INSERT INTO main.t (b) VALUES ('v')",
                "INSERT INTO main.t SELECT WITH(v AS a + 10, IF(v NOT BETWEEN -2147483648 AND 2147483647, ERROR('Integer Overflow in INT32 addition'), v)), b FROM main.t",
                "INSERT INTO main.t (b, a) SELECT 'n' AS b, 5 AS a",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "TRUNCATE",
            statements: &["TRUNCATE t"],
            probes: &["t"],
            expected_statements: &["TRUNCATE TABLE main.t"],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "MERGE",
            statements: &[
                "MERGE INTO t USING u ON t.a = u.a WHEN MATCHED THEN UPDATE SET b = u.c WHEN NOT MATCHED THEN INSERT VALUES (u.a, u.c)",
                "MERGE INTO t USING u ON t.a = u.a WHEN MATCHED THEN DELETE",
                "MERGE INTO t USING u USING (a) WHEN MATCHED THEN UPDATE SET b = u.c",
            ],
            probes: &["t"],
            expected_statements: &[
                "MERGE main.t AS t USING main.u AS u ON t.a = u.a WHEN MATCHED THEN UPDATE SET b = u.c WHEN NOT MATCHED THEN INSERT VALUES (u.a, u.c)",
                "MERGE main.t AS t USING main.u AS u ON t.a = u.a WHEN MATCHED THEN DELETE",
                "MERGE main.t AS t USING main.u AS u ON t.a = u.a WHEN MATCHED THEN UPDATE SET b = u.c",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "CREATE TABLE AS, OR REPLACE, views and DROP",
            statements: &[
                "CREATE TABLE t2 AS SELECT a * 2 AS a2, b FROM t WHERE a > 1",
                "CREATE OR REPLACE TABLE t AS SELECT a FROM t WHERE a < 3",
                "CREATE SECURE VIEW v AS SELECT a FROM t",
                "CREATE OR REPLACE VIEW v (x) AS SELECT a FROM t",
                "DROP VIEW v",
                "DROP TABLE t2",
                "DROP TABLE IF EXISTS nope",
            ],
            probes: &["t"],
            expected_statements: &[
                "CREATE TABLE main.t2 AS SELECT WITH(v AS a * 2, IF(v NOT BETWEEN -2147483648 AND 2147483647, ERROR('Integer Overflow in INT32 multiplication'), v)) AS a2, b FROM main.t WHERE a > 1",
                "CREATE OR REPLACE TABLE main.t AS SELECT a FROM main.t WHERE a < 3",
                "CREATE VIEW main.v AS SELECT a FROM main.t",
                "CREATE OR REPLACE VIEW main.v (x) AS SELECT a FROM main.t",
                "DROP VIEW main.v",
                "DROP TABLE main.t2",
                "DROP TABLE IF EXISTS main.nope",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "schemas",
            statements: &[
                "CREATE SCHEMA s",
                "CREATE SCHEMA IF NOT EXISTS s",
                "CREATE TABLE s.u2 (a INTEGER)",
                "CREATE SCHEMA memory.s3",
                "CREATE TABLE memory.s3.t AS SELECT a FROM t",
            ],
            probes: &["t"],
            expected_statements: &[
                "CREATE SCHEMA s",
                "CREATE SCHEMA IF NOT EXISTS s",
                "CREATE TABLE s.u2 (a INT64)",
                "CREATE SCHEMA s3",
                "CREATE TABLE s3.t AS SELECT a FROM main.t",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "ALTER TABLE",
            statements: &[
                "ALTER TABLE t ALTER COLUMN a SET DEFAULT 9",
                "INSERT INTO t (b) VALUES ('d')",
                "ALTER TABLE t ALTER COLUMN a TYPE BIGINT",
                "ALTER TABLE t ADD COLUMN c DOUBLE",
                "ALTER TABLE t RENAME COLUMN b TO c2",
                "ALTER TABLE t DROP COLUMN c",
                "ALTER TABLE u RENAME TO u2",
                "ALTER TABLE IF EXISTS u2 RENAME TO u3",
                "CREATE TABLE c (a VARCHAR USING COMPRESSION dictionary, n INTEGER DEFAULT 3)",
                "CREATE TABLE k (n INTEGER NOT NULL)",
            ],
            probes: &["t"],
            expected_statements: &[
                "ALTER TABLE main.t ALTER COLUMN a SET DEFAULT 9",
                "INSERT INTO main.t (b) VALUES ('d')",
                "ALTER TABLE main.t ALTER COLUMN a SET DATA TYPE INT64",
                "ALTER TABLE main.t ADD COLUMN c FLOAT64",
                "ALTER TABLE main.t RENAME COLUMN b TO c2",
                "ALTER TABLE main.t DROP COLUMN c",
                "ALTER TABLE main.u RENAME TO u2",
                "ALTER TABLE IF EXISTS main.u2 RENAME TO u3",
                "CREATE TABLE main.c (a STRING, n INT64 DEFAULT 3)",
                "CREATE TABLE main.k (n INT64 NOT NULL)",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "ADD COLUMN with a default remakes the table, its old rows filled and every column's default kept",
            statements: &[
                "ALTER TABLE t ALTER COLUMN a SET DEFAULT 9",
                "ALTER TABLE t ADD COLUMN c DOUBLE DEFAULT 1.5",
                "INSERT INTO t (b) VALUES ('d')",
                "ALTER TABLE t DROP COLUMN b",
                "ALTER TABLE t ADD COLUMN n INTEGER DEFAULT 2",
            ],
            probes: &["t"],
            expected_statements: &[
                "ALTER TABLE main.t ALTER COLUMN a SET DEFAULT 9",
                "CREATE OR REPLACE TABLE main.t (a INT64 DEFAULT 9, b STRING, c FLOAT64 DEFAULT 1.5) AS SELECT a, b, CAST(1.5 AS FLOAT64) AS c FROM main.t",
                "INSERT INTO main.t (b) VALUES ('d')",
                "ALTER TABLE main.t DROP COLUMN b",
                "CREATE OR REPLACE TABLE main.t (a INT64 DEFAULT 9, c FLOAT64 DEFAULT 1.5, n INT64 DEFAULT 2) AS SELECT a, c, CAST(2 AS INT64) AS n FROM main.t",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "prepared INSERTs run by EXECUTE IMMEDIATE, each value bound to its parameter by position or by name",
            statements: &[
                "PREPARE p AS INSERT INTO t VALUES (?, 'w')",
                "PREPARE q AS INSERT INTO t (b, a) VALUES ($b, $a)",
                "PREPARE r AS INSERT INTO t VALUES ($2, $1)",
                "EXECUTE p(4)",
                "EXECUTE q(a := 5, b := 'v')",
                "EXECUTE r('u', 6)",
                "EXECUTE p(NULL)",
            ],
            probes: &["t"],
            expected_statements: &[
                "DECLARE p STRING DEFAULT 'INSERT INTO main.t VALUES (@p1, \\'w\\')'",
                "DECLARE q STRING DEFAULT 'INSERT INTO main.t (b, a) VALUES (@b, @a)'",
                "DECLARE r STRING DEFAULT 'INSERT INTO main.t VALUES (@p2, @p1)'",
                "EXECUTE IMMEDIATE p USING 4 AS p1",
                "EXECUTE IMMEDIATE q USING 5 AS a, 'v' AS b",
                "EXECUTE IMMEDIATE r USING 'u' AS p1, 6 AS p2",
                "EXECUTE IMMEDIATE p USING CAST(NULL AS INT64) AS p1",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "a table in a schema the case made, read under its schema, beside `t` of the default one",
            statements: &[
                "CREATE SCHEMA s",
                "CREATE TABLE s.t AS SELECT a, b FROM t WHERE a > 1",
                "INSERT INTO t SELECT a, b FROM S.T",
                "INSERT INTO t SELECT a, b FROM memory.s.t",
                "DELETE FROM t WHERE a > 2",
                "INSERT INTO t SELECT a, b FROM t WHERE a = 1",
            ],
            probes: &["t"],
            expected_statements: &[
                "CREATE SCHEMA s",
                "CREATE TABLE s.t AS SELECT a, b FROM main.t WHERE a > 1",
                "INSERT INTO main.t SELECT a, b FROM s.t",
                "INSERT INTO main.t SELECT a, b FROM s.t",
                "DELETE FROM main.t WHERE a > 2",
                "INSERT INTO main.t SELECT a, b FROM main.t WHERE a = 1",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "a committed transaction",
            statements: &[
                "BEGIN TRANSACTION",
                "INSERT INTO t VALUES (4, 'w')",
                "COMMIT",
            ],
            probes: &["t"],
            expected_statements: &[
                "BEGIN TRANSACTION",
                "INSERT INTO main.t VALUES (4, 'w')",
                "COMMIT TRANSACTION",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "a transaction ABORT undoes",
            statements: &["BEGIN", "DELETE FROM t WHERE a > 1", "ABORT"],
            probes: &["t"],
            expected_statements: &[
                "BEGIN TRANSACTION",
                "DELETE FROM main.t WHERE a > 1",
                "ROLLBACK TRANSACTION",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "variables declared, set, reset and read as the literal each holds",
            statements: &[
                "SET VARIABLE v TO 'p'",
                "SET VARIABLE w = -4",
                "SET VARIABLE v = 'q'",
                "INSERT INTO t VALUES (getvariable('w'), getvariable('V'))",
                "RESET VARIABLE v",
                "UPDATE t SET b = getvariable('v') WHERE a = getvariable('w')",
            ],
            probes: &["t"],
            expected_statements: &[
                "DECLARE v DEFAULT 'p'",
                "DECLARE w DEFAULT -4",
                "SET v = 'q'",
                "INSERT INTO main.t VALUES (-4, 'q')",
                "SET v = NULL",
                "UPDATE main.t SET b = NULL WHERE a = (-4)",
            ],
            expected_divergences: &[],
        },
    ];
    for test_case in test_cases {
        let effect = converted(test_case.statements, test_case.probes)
            .unwrap_or_else(|reason| panic!("{}: {reason}", test_case.description));
        let divergences: Vec<&str> = effect
            .provenance
            .divergences
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            effect.statements, test_case.expected_statements,
            "{}",
            test_case.description
        );
        assert_eq!(
            divergences, test_case.expected_divergences,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdb_ddl_or_dml_bigquery_runs_otherwise_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "a view calling a function BigQuery computes only in a temporary function, which a view cannot call",
            query: "CREATE VIEW g AS SELECT gcd(a, 6) AS r FROM t",
            expected_reason: "BigQuery views cannot call temporary functions",
        },
        RefuseTestCase {
            description: "a table made by calling a function BigQuery computes only in a temporary function",
            query: "CREATE TABLE g AS SELECT gcd(a, 6) AS r FROM t",
            expected_reason: "no rule defines the temporary JavaScript function",
        },
        RefuseTestCase {
            description: "a schema-qualified read of a schema no statement made",
            query: "INSERT INTO t SELECT a, b FROM s.t",
            expected_reason: "names no relation",
        },
        RefuseTestCase {
            description: "a read through another database's catalog",
            query: "INSERT INTO t SELECT a, b FROM other.main.t",
            expected_reason: "catalog other than",
        },
        RefuseTestCase {
            description: "a PRIMARY KEY BigQuery does not enforce",
            query: "CREATE TABLE k (a INTEGER PRIMARY KEY)",
            expected_reason: "enforces no",
        },
        RefuseTestCase {
            description: "a table CHECK constraint",
            query: "CREATE TABLE c (a INTEGER, CONSTRAINT pos CHECK (a > 0))",
            expected_reason: "enforces no",
        },
        RefuseTestCase {
            description: "ADD CONSTRAINT",
            query: "ALTER TABLE t ADD CONSTRAINT c1 UNIQUE (a)",
            expected_reason: "enforces no",
        },
        RefuseTestCase {
            description: "ADD COLUMN with a DECIMAL default no DOUBLE holds exactly",
            query: "ALTER TABLE t ADD COLUMN c DOUBLE DEFAULT 0.1",
            expected_reason: "no rule stores",
        },
        RefuseTestCase {
            description: "an integer past INTEGER's range",
            query: "INSERT INTO t VALUES (3000000000, 'big')",
            expected_reason: "INTEGER column `a`",
        },
        RefuseTestCase {
            description: "a BIGINT value into an INTEGER column",
            query: "UPDATE t SET a = CAST(a AS BIGINT)",
            expected_reason: "INTEGER column `a`",
        },
        RefuseTestCase {
            description: "INSERT OR REPLACE, which needs an enforced key",
            query: "INSERT OR REPLACE INTO t VALUES (1, 'n')",
            expected_reason: "conflict_action",
        },
        RefuseTestCase {
            description: "ON CONFLICT",
            query: "INSERT INTO t VALUES (2, 'n') ON CONFLICT DO NOTHING",
            expected_reason: "on_conflict",
        },
        RefuseTestCase {
            description: "RETURNING",
            query: "UPDATE t SET a = a + 1 RETURNING a, b",
            expected_reason: "returning",
        },
        RefuseTestCase {
            description: "a type change BigQuery stores otherwise",
            query: "ALTER TABLE t ALTER COLUMN a TYPE VARCHAR",
            expected_reason: "no rule changes",
        },
        RefuseTestCase {
            description: "renaming a view, which BigQuery cannot",
            query: "ALTER VIEW t RENAME TO t9",
            expected_reason: "not a view",
        },
        RefuseTestCase {
            description: "a table name BigQuery matches by case",
            query: "DELETE FROM T",
            expected_reason: "lowercase",
        },
        RefuseTestCase {
            description: "a table no statement made",
            query: "DELETE FROM nope",
            expected_reason: "no statement before this one made",
        },
    ];
    for test_case in test_cases {
        let reason = converted(&[test_case.query], &["t"]).expect_err(test_case.description);
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_a_view_over_a_table_a_later_statement_changes_when_converted_then_reading_the_view_is_refused()
 {
    let test_cases = [
        EffectRefuseTestCase {
            description: "ADD COLUMN, after which DuckDB's view reads the new column too",
            statements: &[
                "CREATE VIEW v AS SELECT * FROM u",
                "ALTER TABLE u ADD COLUMN d INTEGER",
                "INSERT INTO t SELECT * FROM v",
            ],
            expected_reason: "names no relation",
        },
        EffectRefuseTestCase {
            description: "CREATE OR REPLACE TABLE under the view's table",
            statements: &[
                "CREATE VIEW v AS SELECT * FROM u",
                "CREATE OR REPLACE TABLE u (a INTEGER, c VARCHAR, d INTEGER)",
                "INSERT INTO t SELECT a, c FROM v",
            ],
            expected_reason: "names no relation",
        },
        EffectRefuseTestCase {
            description: "RENAME COLUMN of a column the view reads",
            statements: &[
                "CREATE VIEW v AS SELECT a, c FROM u",
                "ALTER TABLE u RENAME COLUMN a TO e",
                "INSERT INTO t SELECT a, c FROM v",
            ],
            expected_reason: "names no relation",
        },
        EffectRefuseTestCase {
            description: "a MERGE's NOT MATCHED INSERT reading the target, which has no row there",
            statements: &[
                "MERGE INTO t USING u ON t.a = u.a WHEN NOT MATCHED THEN INSERT VALUES (t.a, u.c)",
            ],
            expected_reason: "`t` names no relation",
        },
    ];
    for test_case in test_cases {
        let reason = converted(test_case.statements, &["t"]).expect_err(test_case.description);
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_a_transaction_or_variable_bigquery_runs_otherwise_when_converted_then_it_is_refused() {
    let test_cases = [
        EffectRefuseTestCase {
            description: "a transaction the statements leave open",
            statements: &["BEGIN", "INSERT INTO t VALUES (4, 'w')"],
            expected_reason: "leave a transaction open",
        },
        EffectRefuseTestCase {
            description: "DDL inside a transaction",
            statements: &["BEGIN", "CREATE TABLE z (a INTEGER)", "COMMIT"],
            expected_reason: "no DDL",
        },
        EffectRefuseTestCase {
            description: "COMMIT with no transaction open",
            statements: &["COMMIT"],
            expected_reason: "no transaction is open",
        },
        EffectRefuseTestCase {
            description: "a variable first set after another statement",
            statements: &["INSERT INTO t VALUES (4, 'w')", "SET VARIABLE v = 4"],
            expected_reason: "only at the start of the script",
        },
        EffectRefuseTestCase {
            description: "a variable whose value changes type",
            statements: &["SET VARIABLE v = 4", "SET VARIABLE v = 'p'"],
            expected_reason: "changes type",
        },
        EffectRefuseTestCase {
            description: "a variable set to an expression",
            statements: &["SET VARIABLE v = 1 + 1"],
            expected_reason: "other than one literal",
        },
        EffectRefuseTestCase {
            description: "a variable first set to NULL",
            statements: &["SET VARIABLE v = NULL"],
            expected_reason: "from NULL alone",
        },
        EffectRefuseTestCase {
            description: "getvariable of a variable no statement set",
            statements: &["INSERT INTO t VALUES (getvariable('v'), 'w')"],
            expected_reason: "reads no variable",
        },
        EffectRefuseTestCase {
            description: "getvariable in a view, which DuckDB reads again each time",
            statements: &[
                "SET VARIABLE v = 4",
                "CREATE VIEW x AS SELECT getvariable('v') AS a",
            ],
            expected_reason: "getvariable",
        },
        EffectRefuseTestCase {
            description: "ADD COLUMN with a default to a table with a NOT NULL column",
            statements: &[
                "CREATE TABLE k (n INTEGER NOT NULL)",
                "ALTER TABLE k ADD COLUMN c INTEGER DEFAULT 1",
            ],
            expected_reason: "NOT NULL column",
        },
        EffectRefuseTestCase {
            description: "a parameter inside an expression",
            statements: &[
                "PREPARE p AS INSERT INTO t VALUES ($1 + 1, 'w')",
                "EXECUTE p(4)",
            ],
            expected_reason: "binds a query parameter",
        },
        EffectRefuseTestCase {
            description: "a bare ? DuckDB numbers after the highest numbered parameter, leaving a gap",
            statements: &[
                "PREPARE p AS INSERT INTO t VALUES (?2, ?)",
                "EXECUTE p(4, 'w')",
            ],
            expected_reason: "`1`, which the prepared statement has no parameter for",
        },
        EffectRefuseTestCase {
            description: "named and numbered parameters in one statement",
            statements: &[
                "PREPARE p AS INSERT INTO t VALUES ($1, $b)",
                "EXECUTE p(4, b := 'w')",
            ],
            expected_reason: "Mixing named and positional parameters",
        },
        EffectRefuseTestCase {
            description: "EXECUTE after the table it inserts into was made again with other types",
            statements: &[
                "PREPARE p AS INSERT INTO t VALUES ($1, 'w')",
                "DROP TABLE t",
                "CREATE TABLE t (a VARCHAR, b VARCHAR)",
                "EXECUTE p(4)",
            ],
            expected_reason: "changed the table `t` it inserts into",
        },
        EffectRefuseTestCase {
            description: "a MERGE updating from a source key inserted twice, which DuckDB applies twice and BigQuery rejects",
            statements: &[
                "INSERT INTO u VALUES (2, 'v')",
                "MERGE INTO t USING u ON t.a = u.a WHEN MATCHED THEN UPDATE SET b = u.c",
            ],
            expected_reason: "may match a target row more than once",
        },
        EffectRefuseTestCase {
            description: "a MERGE deleting by a source key an UPDATE may have repeated",
            statements: &[
                "UPDATE u SET a = 2",
                "MERGE INTO t USING u ON t.a = u.a WHEN MATCHED THEN DELETE",
            ],
            expected_reason: "may match a target row more than once",
        },
        EffectRefuseTestCase {
            description: "a MERGE matching a DOUBLE key, which compares distinct integers past 2^53 as equal",
            statements: &[
                "CREATE TABLE d (k DOUBLE, v INTEGER)",
                "INSERT INTO d VALUES (9007199254740992, 0)",
                "CREATE TABLE e (k BIGINT, v INTEGER)",
                "INSERT INTO e VALUES (9007199254740992, 10), (9007199254740993, 20)",
                "MERGE INTO d USING e ON d.k = e.k WHEN MATCHED THEN UPDATE SET v = e.v",
            ],
            expected_reason: "may match a target row more than once",
        },
        EffectRefuseTestCase {
            description: "PREPARE of an INSERT from a query",
            statements: &["PREPARE p AS INSERT INTO t SELECT a, b FROM t", "EXECUTE p"],
            expected_reason: "INSERT from a query",
        },
        EffectRefuseTestCase {
            description: "a variable named as a prepared statement",
            statements: &[
                "PREPARE p AS INSERT INTO t VALUES ($1, 'w')",
                "SET VARIABLE p = 1",
            ],
            expected_reason: "holds in a variable of that name",
        },
        EffectRefuseTestCase {
            description: "PREPARE after another statement",
            statements: &[
                "INSERT INTO t VALUES (4, 'w')",
                "PREPARE p AS INSERT INTO t VALUES ($1, 'w')",
            ],
            expected_reason: "only at the start of the script",
        },
        EffectRefuseTestCase {
            description: "PREPARE of a statement other than INSERT",
            statements: &["PREPARE p AS DELETE FROM t WHERE a = $1", "EXECUTE p(1)"],
            expected_reason: "other than INSERT",
        },
        EffectRefuseTestCase {
            description: "EXECUTE of a value DuckDB casts to the parameter's type",
            statements: &[
                "PREPARE p AS INSERT INTO t VALUES ($1, 'w')",
                "EXECUTE p('4')",
            ],
            expected_reason: "no rule stores",
        },
        EffectRefuseTestCase {
            description: "EXECUTE of an expression",
            statements: &[
                "PREPARE p AS INSERT INTO t VALUES ($1, 'w')",
                "EXECUTE p(2 + 2)",
            ],
            expected_reason: "other than one literal",
        },
        EffectRefuseTestCase {
            description: "EXECUTE of fewer values than parameters",
            statements: &["PREPARE p AS INSERT INTO t VALUES ($1, $2)", "EXECUTE p(4)"],
            expected_reason: "takes 2 parameters and EXECUTE passes 1",
        },
        EffectRefuseTestCase {
            description: "EXECUTE of a name no statement prepared",
            statements: &["EXECUTE p(4)"],
            expected_reason: "prepared `p`",
        },
        EffectRefuseTestCase {
            description: "a setting",
            statements: &["SET threads = 1"],
            expected_reason: "a setting",
        },
    ];
    for test_case in test_cases {
        let reason = converted(test_case.statements, &["t"]).expect_err(test_case.description);
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}

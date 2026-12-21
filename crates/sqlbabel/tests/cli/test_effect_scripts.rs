//! DDL, DML and transaction scripts converted by `sqlbabel convert` with the effect rules.

use crate::helpers::{convert_outcome, convert_streams, run_convert, script_rows};
use crate::test_types::{
    ConvertTestCase, MergeCountTestCase, MergeMatchTestCase, RunErrorTestCase, ScriptTestCase,
    ZoneScriptTestCase,
};

/// DuckDB's error for a MERGE that affects one target row twice, which the converted guard raises.
const MATCHED_TWICE: &str = "MERGE INTO command cannot affect the same target row more than once";

#[test]
fn given_source_metadata_when_converting_then_the_refusal_names_the_command() {
    let test_cases = [
        ConvertTestCase {
            description: "table inventory needs the source catalog",
            sql: "SHOW TABLES",
            flags: &[],
            mention: "SHOW TABLES needs Snowflake catalog metadata",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a description needs the source column attributes",
            sql: "DESC TABLE orders",
            flags: &[],
            mention: "DESCRIBE TABLE needs Snowflake catalog metadata",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "local indexes do not identify hybrid indexes",
            sql: "SHOW INDEXES",
            flags: &[],
            mention: "including hybrid table indexes",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a stage listing needs its remote files",
            sql: "LIST @inbox",
            flags: &[],
            mention: "LIST needs access to the Snowflake stage",
            expected_outcome: convert_outcome(1, false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_metric_association_when_converting_then_the_refusal_names_the_missing_effect() {
    let test_cases = [
        ConvertTestCase {
            description: "a predicate metric needs persistent attachment",
            sql: "ALTER TABLE items ADD DATA METRIC FUNCTION SNOWFLAKE.CORE.ACCEPTED_VALUES_PERCENT ON (id, id -> id > 0)",
            flags: &[],
            mention: "DuckDB has no metric associations or scheduler for ACCEPTED_VALUES_PERCENT. Run the metric's SQL directly instead.",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "the composite key metric needs the same scheduling effect",
            sql: "ALTER TABLE items ADD DATA METRIC FUNCTION SNOWFLAKE.CORE.REFERENTIAL_INTEGRITY_COUNT ON (id, part, TABLE(parents(id, part)))",
            flags: &[],
            mention: "DuckDB has no metric associations or scheduler for REFERENTIAL_INTEGRITY_COUNT.",
            expected_outcome: convert_outcome(1, false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_manual_partitions_when_binding_parquet_then_only_delta_names_the_trial_limit() {
    let test_cases = [
        ConvertTestCase {
            description: "a Parquet binding cannot establish Delta partition membership",
            sql: "CREATE EXTERNAL TABLE parts (region VARCHAR AS (PARSE_JSON(METADATA$EXTERNAL_TABLE_PARTITION):region::VARCHAR), \
                  id INT AS (VALUE:id::INT)) PARTITION BY (region) LOCATION=@lake PARTITION_TYPE=USER_SPECIFIED \
                  AUTO_REFRESH=FALSE REFRESH_ON_CREATE=FALSE FILE_FORMAT=(TYPE=PARQUET) TABLE_FORMAT=DELTA",
            flags: &["--bind", "@lake=parts.parquet"],
            mention: "Snowflake rejected USER_SPECIFIED partitions on a Delta external table in the trial",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "ordinary Parquet still needs a matching partition registration",
            sql: "CREATE EXTERNAL TABLE parts (region VARCHAR AS (PARSE_JSON(METADATA$EXTERNAL_TABLE_PARTITION):region::VARCHAR), \
                  id INT AS (VALUE:id::INT)) PARTITION BY (region) LOCATION=@lake PARTITION_TYPE=USER_SPECIFIED \
                  FILE_FORMAT=(TYPE=PARQUET) /* TABLE_FORMAT=DELTA */",
            flags: &["--bind", "@lake=parts.parquet"],
            mention: "matching ADD PARTITION",
            expected_outcome: convert_outcome(1, false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_bigquery_script_of_ddl_dml_and_session_statements_when_converted_and_run_on_duckdb_then_the_tables_hold_what_bigquery_leaves()
 {
    let tables =
        "(SELECT table_name FROM information_schema.tables WHERE table_schema = 's' ORDER BY 1)";
    let test_cases = [
        ZoneScriptTestCase {
            description: "CREATE SCHEMA and CREATE TABLE make the table",
            sql: "CREATE SCHEMA s; CREATE TABLE s.t (x INT64, y STRING); CREATE TABLE s.u (x INT64)",
            table: tables,
            expected_rows: &["t", "u"],
        },
        ZoneScriptTestCase {
            description: "ALTER TABLE adds a column the next INSERT fills",
            sql: "CREATE SCHEMA s; CREATE TABLE s.t (x INT64); ALTER TABLE s.t ADD COLUMN y STRING; INSERT INTO s.t VALUES (1, 'a')",
            table: "s.t",
            expected_rows: &["1|a"],
        },
        ZoneScriptTestCase {
            description: "DROP TABLE removes the table",
            sql: "CREATE SCHEMA s; CREATE TABLE s.t (x INT64); CREATE TABLE s.u (x INT64); DROP TABLE s.u",
            table: tables,
            expected_rows: &["t"],
        },
        ZoneScriptTestCase {
            description: "INSERT then UPDATE",
            sql: "CREATE SCHEMA s; CREATE TABLE s.t (x INT64, y STRING); INSERT INTO s.t VALUES (1, 'a'), (2, 'b'); UPDATE s.t SET y = 'c' WHERE x = 2",
            table: "(SELECT * FROM s.t ORDER BY x)",
            expected_rows: &["1|a", "2|c"],
        },
        ZoneScriptTestCase {
            description: "INSERT then DELETE",
            sql: "CREATE SCHEMA s; CREATE TABLE s.t (x INT64, y STRING); INSERT INTO s.t VALUES (1, 'a'), (2, 'b'); DELETE FROM s.t WHERE x = 1",
            table: "s.t",
            expected_rows: &["2|b"],
        },
        ZoneScriptTestCase {
            description: "MERGE inserts the unmatched source row",
            sql: "CREATE SCHEMA s; CREATE TABLE s.t (x INT64, y STRING); CREATE TABLE s.u (x INT64, y STRING); INSERT INTO s.t VALUES (1, 'a'); INSERT INTO s.u VALUES (1, 'z'), (3, 'c'); MERGE s.t USING s.u ON t.x = u.x WHEN NOT MATCHED THEN INSERT ROW",
            table: "(SELECT * FROM s.t ORDER BY x)",
            expected_rows: &["1|a", "3|c"],
        },
        ZoneScriptTestCase {
            description: "a committed transaction keeps its INSERT",
            sql: "CREATE SCHEMA s; CREATE TABLE s.t (x INT64, y STRING); BEGIN TRANSACTION; INSERT INTO s.t VALUES (1, 'a'); COMMIT TRANSACTION",
            table: "s.t",
            expected_rows: &["1|a"],
        },
        ZoneScriptTestCase {
            description: "a rolled-back transaction undoes its INSERT",
            sql: "CREATE SCHEMA s; CREATE TABLE s.t (x INT64, y STRING); INSERT INTO s.t VALUES (1, 'a'); BEGIN TRANSACTION; INSERT INTO s.t VALUES (2, 'b'); ROLLBACK TRANSACTION",
            table: "s.t",
            expected_rows: &["1|a"],
        },
    ];
    for test_case in test_cases {
        let rows = script_rows("bigquery", test_case.sql, test_case.table);

        assert_eq!(
            rows.as_deref(),
            Ok(test_case
                .expected_rows
                .iter()
                .map(|row| (*row).to_owned())
                .collect::<Vec<_>>()
                .as_slice()),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_duckdb_script_of_statements_when_converting_for_bigquery_then_each_reads_what_the_ones_before_it_defined()
 {
    let test_cases = [
        ScriptTestCase {
            description: "a duckdb schema and table created, then rows inserted, updated and deleted, for BigQuery",
            dialect: "duckdb",
            sql: "CREATE SCHEMA s; CREATE TABLE s.t (x INTEGER, y VARCHAR); INSERT INTO s.t VALUES (1, 'a'), (2, 'b'); UPDATE s.t SET y = 'c' WHERE x = 2; DELETE FROM s.t WHERE x = 1",
            expected_stdout: "CREATE SCHEMA s;\nCREATE TABLE s.t (x INT64, y STRING);\nINSERT INTO s.t VALUES (1, 'a'), (2, 'b');\nUPDATE s.t SET y = 'c' WHERE x = 2;\nDELETE FROM s.t WHERE x = 1\n",
            expected_mention: "sqlbabel convert: done, converted\n",
        },
        ScriptTestCase {
            description: "a duckdb view created and dropped, then a table truncated, for BigQuery",
            dialect: "duckdb",
            sql: "CREATE TABLE t (x INTEGER); CREATE VIEW v AS SELECT x FROM t; DROP VIEW v; TRUNCATE t",
            expected_stdout: "CREATE TABLE main.t (x INT64);\nCREATE VIEW main.v AS SELECT x FROM main.t;\nDROP VIEW main.v;\nTRUNCATE TABLE main.t\n",
            expected_mention: "sqlbabel convert: done, converted\n",
        },
        ScriptTestCase {
            description: "one duckdb CREATE TABLE, for BigQuery",
            dialect: "duckdb",
            sql: "CREATE TABLE t (x INTEGER)",
            expected_stdout: "CREATE TABLE main.t (x INT64)\n",
            expected_mention: "sqlbabel convert: done, converted\n",
        },
    ];
    for test_case in test_cases {
        let (stdout, stderr) = convert_streams(
            test_case.sql,
            &[
                "--no-config",
                "--dialect",
                test_case.dialect,
                "--target",
                "bigquery",
            ],
        );
        assert_eq!(
            stdout, test_case.expected_stdout,
            "{}",
            test_case.description
        );
        assert!(
            stderr.contains(test_case.expected_mention),
            "{}: {stderr}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_script_writing_static_partitions_when_run_on_duckdb_then_the_table_holds_what_databricks_recorded()
 {
    let setup = "CREATE TABLE p (a INT, b INT) PARTITIONED BY (b); INSERT INTO p VALUES (1, 1), (2, 2), (3, 1)";
    let test_cases = [
        ZoneScriptTestCase {
            description: "an INSERT into a static partition writes the spec's value in the partition column",
            sql: "INSERT INTO p PARTITION (b = 3) VALUES (7)",
            table: "(SELECT * FROM p ORDER BY a)",
            expected_rows: &["1|1", "2|2", "3|1", "7|3"],
        },
        ZoneScriptTestCase {
            description: "INSERT OVERWRITE of a static partition replaces that partition's rows and keeps the others",
            sql: "INSERT OVERWRITE p PARTITION (b = 1) VALUES (9)",
            table: "(SELECT * FROM p ORDER BY a)",
            expected_rows: &["2|2", "9|1"],
        },
    ];
    for test_case in test_cases {
        let rows = script_rows(
            "databricks",
            &format!("{setup}; {}", test_case.sql),
            test_case.table,
        );

        assert_eq!(
            rows.as_deref(),
            Ok(test_case
                .expected_rows
                .iter()
                .map(|row| (*row).to_owned())
                .collect::<Vec<_>>()
                .as_slice()),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_script_a_sql_warehouse_rejects_when_run_on_duckdb_then_it_raises_at_that_statement()
 {
    let setup = "CREATE TABLE p (a INT, b INT) PARTITIONED BY (b); INSERT INTO p VALUES (1, 1)";
    let test_cases = [
        RunErrorTestCase {
            description: "CACHE TABLE raises, as a SQL warehouse rejects it",
            sql: "CACHE TABLE p",
            expected_mention: "statement unsupported: CACHE TABLE of `p` runs on no SQL warehouse",
        },
        RunErrorTestCase {
            description: "DROP PARTITION raises, as Databricks rejects it for a Delta table",
            sql: "ALTER TABLE p DROP PARTITION (b = 1)",
            expected_mention: "statement unsupported: ALTER TABLE DROP PARTITION of the Delta table `p`",
        },
    ];
    for test_case in test_cases {
        let rows = script_rows("databricks", &format!("{setup}; {}", test_case.sql), "p");

        assert!(
            rows.as_ref()
                .is_err_and(|error| error.contains(test_case.expected_mention)),
            "{}: {rows:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_merge_whose_lone_delete_matches_a_target_row_twice_when_running_then_it_counts_the_row_once()
 {
    let test_cases = [MergeCountTestCase {
        description: "a lone unconditional DELETE whose source matches target row 2 twice",
        script: "CREATE TABLE t (a INT, b STRING); INSERT INTO t VALUES (1, 'x'), (2, 'y'); \
                 CREATE TABLE s (a INT, k INT, b STRING); INSERT INTO s VALUES (2, 1, 'm'), (2, 2, 'n'), (3, 1, 'o'); \
                 MERGE INTO t USING s ON t.a = s.a WHEN MATCHED THEN DELETE",
        expected_affected: 1,
        expected_keys: &[1],
    }];
    for test_case in test_cases {
        let (converted, stderr) = convert_streams(
            test_case.script,
            &["--no-config", "--dialect", "databricks"],
        );
        let (setup, merge) = converted
            .trim_end()
            .rsplit_once('\n')
            .unwrap_or_else(|| panic!("{}: no converted script: {stderr}", test_case.description));
        let connection = duckdb::Connection::open_in_memory().expect("DuckDB opens");
        connection.execute_batch(setup).expect("the setup runs");
        let affected: i64 = connection
            .query_row(merge, [], |row| row.get(0))
            .expect("the MERGE runs");
        let keys: Vec<i64> = connection
            .prepare("SELECT a FROM t ORDER BY a")
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| row.get(0))
                    .and_then(Iterator::collect)
            })
            .expect("the target reads");

        assert_eq!(
            (affected, keys),
            (
                test_case.expected_affected,
                test_case.expected_keys.to_vec()
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_merge_whose_source_matches_a_target_row_twice_when_running_then_it_raises_where_the_source_dialect_does()
 {
    const POSTGRES: &str = "CREATE TABLE t (a integer, b text); INSERT INTO t VALUES (1, 'x'), (2, 'y'); \
        CREATE TABLE s (a integer, k integer, b text); INSERT INTO s VALUES (2, 1, 'm'), (2, 2, 'n'), (3, 1, 'o')";
    const BIGQUERY: &str = "CREATE TABLE t (a INT64, b STRING); INSERT INTO t VALUES (1, 'x'), (2, 'y'); \
        CREATE TABLE s (a INT64, k INT64, b STRING); INSERT INTO s VALUES (2, 1, 'm'), (2, 2, 'n'), (3, 1, 'o')";
    const DATABRICKS: &str = "CREATE TABLE t (a INT, b STRING); INSERT INTO t VALUES (1, 'x'), (2, 'y'); \
        CREATE TABLE s (a INT, k INT, b STRING); INSERT INTO s VALUES (2, 1, 'm'), (2, 2, 'n'), (3, 1, 'o')";
    let test_cases = [
        MergeMatchTestCase {
            description: "PostgreSQL rejects an UPDATE a second match would repeat",
            dialect: "postgres",
            setup: POSTGRES,
            sql: "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED THEN UPDATE SET b = s.b",
            table: "\"t\"",
            expected_outcome: Err(true),
        },
        MergeMatchTestCase {
            description: "PostgreSQL rejects a DELETE a second match would repeat",
            dialect: "postgres",
            setup: POSTGRES,
            sql: "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED THEN DELETE",
            table: "\"t\"",
            expected_outcome: Err(true),
        },
        MergeMatchTestCase {
            description: "PostgreSQL applies the one match whose first clause updates when the other does nothing",
            dialect: "postgres",
            setup: POSTGRES,
            sql: "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED AND s.k = 1 THEN DO NOTHING \
                  WHEN MATCHED THEN UPDATE SET b = s.b",
            table: "(SELECT * FROM \"t\" ORDER BY \"a\")",
            expected_outcome: Ok(&["1|x", "2|n"]),
        },
        MergeMatchTestCase {
            description: "PostgreSQL updates a target row its source matches once",
            dialect: "postgres",
            setup: POSTGRES,
            sql: "MERGE INTO t USING (SELECT * FROM s WHERE k = 2) AS u ON t.a = u.a \
                  WHEN MATCHED THEN UPDATE SET b = u.b",
            table: "(SELECT * FROM \"t\" ORDER BY \"a\")",
            expected_outcome: Ok(&["1|x", "2|n"]),
        },
        MergeMatchTestCase {
            description: "PostgreSQL tests a WHEN condition only on matched rows, so it never reads an unmatched source row's text as a number",
            dialect: "postgres",
            setup: "CREATE TABLE t (a integer, b text); INSERT INTO t VALUES (1, 'x'); \
                 CREATE TABLE s (a integer, b text); INSERT INTO s VALUES (1, '5'), (2, 'zz')",
            sql: "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED AND CAST(s.b AS integer) > 1 \
                  THEN UPDATE SET b = s.b",
            table: "\"t\"",
            expected_outcome: Ok(&["1|5"]),
        },
        MergeMatchTestCase {
            description: "BigQuery deletes a target row matched twice when no MATCHED clause updates",
            dialect: "bigquery",
            setup: BIGQUERY,
            sql: "MERGE t USING s ON t.a = s.a WHEN MATCHED THEN DELETE",
            table: "(SELECT * FROM main.t ORDER BY a)",
            expected_outcome: Ok(&["1|x"]),
        },
        MergeMatchTestCase {
            description: "BigQuery updates a target row matched twice when its MATCHED clause holds for one match",
            dialect: "bigquery",
            setup: BIGQUERY,
            sql: "MERGE t USING s ON t.a = s.a WHEN MATCHED AND s.k = 2 THEN UPDATE SET b = s.b",
            table: "(SELECT * FROM main.t ORDER BY a)",
            expected_outcome: Ok(&["1|x", "2|n"]),
        },
        MergeMatchTestCase {
            description: "BigQuery rejects a target row matched twice when its MATCHED clause holds for both matches",
            dialect: "bigquery",
            setup: BIGQUERY,
            sql: "MERGE t USING s ON t.a = s.a WHEN MATCHED AND s.k > 0 THEN UPDATE SET b = s.b",
            table: "main.t",
            expected_outcome: Err(true),
        },
        MergeMatchTestCase {
            description: "BigQuery rejects a MERGE whose source matches a target row twice",
            dialect: "bigquery",
            setup: BIGQUERY,
            sql: "MERGE t USING s ON t.a = s.a WHEN MATCHED THEN UPDATE SET b = s.b",
            table: "main.t",
            expected_outcome: Err(true),
        },
        MergeMatchTestCase {
            description: "BigQuery rejects an UPDATE whose FROM matches a target row twice",
            dialect: "bigquery",
            setup: BIGQUERY,
            sql: "UPDATE t SET b = s.b FROM s WHERE t.a = s.a",
            table: "main.t",
            expected_outcome: Err(true),
        },
        MergeMatchTestCase {
            description: "Databricks rejects a MERGE whose source matches a target row twice",
            dialect: "databricks",
            setup: DATABRICKS,
            sql: "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED THEN UPDATE SET b = s.b",
            table: "\"t\"",
            expected_outcome: Err(true),
        },
        MergeMatchTestCase {
            description: "Databricks updates a target row matched twice when its MATCHED condition holds for one match",
            dialect: "databricks",
            setup: DATABRICKS,
            sql: "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED AND s.k = 1 THEN UPDATE SET b = s.b",
            table: "(SELECT * FROM \"t\" ORDER BY \"a\")",
            expected_outcome: Ok(&["1|x", "2|m"]),
        },
        MergeMatchTestCase {
            description: "Databricks rejects a target row matched twice when a conditional DELETE holds for both matches",
            dialect: "databricks",
            setup: DATABRICKS,
            sql: "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED AND s.k > 0 THEN DELETE",
            table: "\"t\"",
            expected_outcome: Err(true),
        },
        MergeMatchTestCase {
            description: "Databricks deletes a target row matched twice when the only matched clause is an unconditional DELETE",
            dialect: "databricks",
            setup: DATABRICKS,
            sql: "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED THEN DELETE",
            table: "\"t\"",
            expected_outcome: Ok(&["1|x"]),
        },
    ];
    for test_case in test_cases {
        let outcome = script_rows(
            test_case.dialect,
            &format!("{}; {}", test_case.setup, test_case.sql),
            test_case.table,
        )
        .map_err(|error| error.contains(MATCHED_TWICE));

        assert_eq!(
            outcome,
            test_case
                .expected_outcome
                .map(|rows| rows.iter().map(|row| (*row).to_owned()).collect::<Vec<_>>()),
            "{}",
            test_case.description
        );
    }
}

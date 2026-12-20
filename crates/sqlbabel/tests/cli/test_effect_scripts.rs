//! DDL, DML and transaction scripts converted by `sqlbabel convert` with the effect rules.

use crate::helpers::{convert_outcome, convert_streams, run_convert, script_rows};
use crate::test_types::{ConvertTestCase, RunErrorTestCase, ScriptTestCase, ZoneScriptTestCase};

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

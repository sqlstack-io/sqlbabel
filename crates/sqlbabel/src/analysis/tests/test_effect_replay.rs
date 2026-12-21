use arrow::array::{Array, StringArray};
use sqlbabel_convert::databricks::analysis::main::analyze_effect::analyze_effect;
use sqlbabel_evidence::replay::main::replay_effect::replay_effect;
use sqlbabel_evidence::replay::models::{ReplaySettings, ReplayedStatement};

use crate::analysis::_helpers::snowflake::conversion::local_sql;
use crate::analysis::constants::STAGE_SCHEMA;
use crate::analysis::main::local_script::local_script;
use crate::analysis::main::managed_script::managed_script;
use crate::analysis::main::stage_script::stage_script;
use crate::analysis::tests::test_types::{
    LocalScriptTestCase, ReplaceReplayTestCase, SnowflakeReplayTestCase, StageReplayTestCase,
};

#[test]
fn given_named_formats_when_renamed_then_the_delimiter_follows_the_csv_name() {
    let test_cases = [
        StageReplayTestCase {
            description: "renamed CSV keeps its delimiter and header count",
            probe: "SELECT FIELD_DELIMITER || ':' || SKIP_HEADER FROM ({read}) WHERE FILE_FORMAT_NAME='ARCHIVE'",
            expected_value: "|:0",
        },
        StageReplayTestCase {
            description: "the previous name now describes JSON without CSV settings",
            probe: "SELECT FILE_FORMAT_TYPE FROM ({read}) WHERE FILE_FORMAT_NAME='INCOMING' AND FIELD_DELIMITER IS NULL AND SKIP_HEADER IS NULL",
            expected_value: "JSON",
        },
    ];
    let sql = "CREATE FILE FORMAT incoming TYPE=CSV; ALTER FILE FORMAT incoming SET FIELD_DELIMITER='|'; ALTER FILE FORMAT incoming RENAME TO archive; CREATE OR ALTER FILE FORMAT incoming TYPE=JSON; SELECT file_format_name, file_format_type, field_delimiter, skip_header, comment FROM information_schema.file_formats WHERE file_format_schema=current_schema() ORDER BY 1";
    let (script, _) = managed_script(sql, 5, false).expect("format declarations");
    let db = duckdb::Connection::open_in_memory().expect("fresh database");
    let (read, changes) = script.split_last().expect("catalogue read");
    db.execute_batch(&changes.join(";"))
        .expect("change formats");
    for test_case in test_cases {
        let actual: String = db
            .query_row(&test_case.probe.replace("{read}", read), [], |row| {
                row.get(0)
            })
            .expect("format settings");
        assert_eq!(
            actual, test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_format_script_when_changing_a_format_then_only_local_options_are_writable() {
    let test_cases = [
        LocalScriptTestCase {
            description: "existing formats are not replaced",
            steps: "CREATE OR ALTER FILE FORMAT incoming TYPE=CSV",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "only CSV has a delimiter",
            steps: "ALTER FILE FORMAT incoming SET FIELD_DELIMITER='|'",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "unknown formats are not dropped",
            steps: "DROP FILE FORMAT missing",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "the name cannot leave this schema",
            steps: "ALTER FILE FORMAT incoming RENAME TO other.incoming",
            expected_converted: false,
        },
    ];
    for test_case in test_cases {
        let sql = format!("CREATE FILE FORMAT incoming TYPE=JSON; {}", test_case.steps);
        assert_eq!(
            managed_script(&sql, 2, false).is_some(),
            test_case.expected_converted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_staged_pair_when_loading_by_name_then_the_current_delimiter_must_match() {
    let setup = "CREATE TABLE items (id INT, units INT); INSERT INTO items VALUES (7, -3); CREATE TABLE received (id INT, units INT); CREATE STAGE inbox; COPY INTO @inbox/rows FROM items FILE_FORMAT = (TYPE = CSV FIELD_DELIMITER = '|' COMPRESSION = NONE) SINGLE = TRUE; CREATE FILE FORMAT incoming TYPE = CSV";
    let load = "COPY INTO received FROM @inbox FILE_FORMAT = (FORMAT_NAME = 'incoming')";
    let test_cases = [
        LocalScriptTestCase {
            description: "the default comma cannot read pipes",
            steps: "ALTER FILE FORMAT incoming SET FIELD_DELIMITER = ','",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "the reader uses the new delimiter",
            steps: "ALTER FILE FORMAT incoming SET FIELD_DELIMITER = '|'",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "a renamed format cannot be read through the old name",
            steps: "ALTER FILE FORMAT incoming SET FIELD_DELIMITER = '|'; ALTER FILE FORMAT incoming RENAME TO renamed",
            expected_converted: false,
        },
    ];
    for test_case in test_cases {
        let sql = format!("{setup}; {}; {load}", test_case.steps);
        let converted = managed_script(&sql, sql.split(';').count(), false);
        assert_eq!(
            converted.is_some(),
            test_case.expected_converted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_empty_table_when_reading_policy_bindings_then_only_local_changes_apply() {
    let setup = "CREATE TRANSIENT TABLE ITEMS (ID INT); CREATE STORAGE LIFECYCLE POLICY KEEP_ALL AS (ID INT) RETURNS BOOLEAN -> FALSE";
    let read = "SELECT COUNT(*) AS N, MAX(REF_ENTITY_NAME) AS OBJECT_NAME, MAX(POLICY_NAME) AS RULE_NAME FROM TABLE(INFORMATION_SCHEMA.POLICY_REFERENCES(POLICY_NAME => 'KEEP_ALL'))";
    let test_cases = [
        LocalScriptTestCase {
            description: "remove the policy just attached",
            steps: "ALTER TABLE ITEMS ADD STORAGE LIFECYCLE POLICY KEEP_ALL ON (ID); ALTER TABLE ITEMS DROP STORAGE LIFECYCLE POLICY",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "an unrelated policy has no local definition",
            steps: "ALTER TABLE ITEMS ADD STORAGE LIFECYCLE POLICY OTHER ON (ID)",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "cannot drop an absent policy",
            steps: "ALTER TABLE ITEMS DROP STORAGE LIFECYCLE POLICY",
            expected_converted: false,
        },
    ];
    for test_case in test_cases {
        let sql = format!("{setup}; {}; {read}", test_case.steps);
        let result = managed_script(&sql, sql.split(';').count(), false);
        assert_eq!(
            result.is_some(),
            test_case.expected_converted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_masked_table_when_read_then_only_visible_rows_reach_the_target() {
    let setup = "CREATE MASKING POLICY HIDE AS (N NUMBER) RETURNS NUMBER -> 8; CREATE ROW ACCESS POLICY LIMIT_ROWS AS (N NUMBER) RETURNS BOOLEAN -> N = 3; CREATE TRANSIENT TABLE STOCK (ID NUMBER, UNITS NUMBER MASKING POLICY HIDE) ROW ACCESS POLICY LIMIT_ROWS ON (ID) AS SELECT COLUMN1, COLUMN2 FROM VALUES (3, 91), (5, 92), (3, 93)";
    let test_cases = [
        LocalScriptTestCase {
            description: "both matching rows are masked",
            steps: "SELECT ID, UNITS FROM STOCK ORDER BY ID",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "the policies cannot be applied to an unrelated table",
            steps: "SELECT ID, UNITS FROM ARCHIVE ORDER BY ID",
            expected_converted: false,
        },
    ];
    for test_case in test_cases {
        let sql = format!("{setup}; {}", test_case.steps);
        let result = managed_script(&sql, sql.split(';').count(), false);
        assert_eq!(
            result.is_some(),
            test_case.expected_converted,
            "{}",
            test_case.description
        );
        let read = "SELECT 3::DECIMAL(38,0) AS ID, 8::DECIMAL(38,0) AS UNITS FROM range(2)";
        assert_eq!(
            result.map(|(sql, _)| sql),
            test_case
                .expected_converted
                .then_some(vec![read.to_owned()])
        );
    }
}

#[test]
fn given_a_materialized_view_when_read_then_only_an_immediate_local_projection_converts() {
    let setup = "CREATE TRANSIENT TABLE pairs (id INT, n INT); INSERT INTO pairs VALUES (1, 7); CREATE MATERIALIZED VIEW adjusted AS SELECT id, n + 3 AS n FROM pairs";
    let test_cases = [
        LocalScriptTestCase {
            description: "read the projected values",
            steps: "SELECT id, n FROM adjusted ORDER BY id",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "the view cannot capture an existing relation",
            steps: "SELECT id, n FROM prior ORDER BY id",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a later write requires refresh semantics",
            steps: "INSERT INTO pairs VALUES (2, 9); SELECT id, n FROM adjusted ORDER BY id",
            expected_converted: false,
        },
    ];
    for test_case in test_cases {
        let sql = format!("{setup}; {}", test_case.steps);
        let converted = managed_script(&sql, sql.split(';').count(), false);
        assert_eq!(
            converted.is_some(),
            test_case.expected_converted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_local_script_when_a_relation_changes_then_only_its_current_shape_is_writable() {
    let test_cases = [
        LocalScriptTestCase {
            description: "numeric spellings of the same source key make a merge ambiguous",
            steps: "CREATE TABLE s (id INT, n INT); INSERT INTO s VALUES (1, 3); INSERT INTO s VALUES (01, 7); CREATE TABLE u (id INT, n INT); INSERT INTO u VALUES (1, 0); MERGE INTO u USING s ON u.id = s.id WHEN MATCHED THEN UPDATE SET n = s.n WHEN NOT MATCHED THEN INSERT (id, n) VALUES (s.id, s.n)",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "appending a column cannot change the existing order",
            steps: "CREATE TABLE u (z INT, a INT); CREATE OR ALTER TABLE u (a INT, z INT, x INT)",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a table copy would lose the default",
            steps: "CREATE TABLE u (id INT, x INT DEFAULT 7); CREATE TABLE v LIKE u",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a populated destination would inflate the affected row total",
            steps: "CREATE TABLE s (a INT, b INT); CREATE TABLE u (a INT, b INT); INSERT INTO u VALUES (7, 3); CREATE TABLE v (a INT, b INT); INSERT ALL INTO u VALUES (a, b) INTO v VALUES (b, a) SELECT a, b FROM s",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a repeated destination must not be counted twice",
            steps: "CREATE TABLE s (a INT, b INT); CREATE TABLE u (a INT, b INT); CREATE TABLE v (a INT, b INT); INSERT ALL INTO u VALUES (a, b) INTO u VALUES (b, a) SELECT a, b FROM s",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "changing an external sequence could reset its next value",
            steps: "CREATE OR ALTER SEQUENCE items INCREMENT = 4",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a sequence cannot be renamed over another one",
            steps: "CREATE SEQUENCE a START = 5 INCREMENT = 2 ORDER; CREATE SEQUENCE b START = 8 INCREMENT = 3 ORDER; ALTER SEQUENCE a RENAME TO b",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a script cannot consume a value before a rebuild",
            steps: "CREATE SEQUENCE items START = 5 INCREMENT = 2 ORDER; SELECT items.NEXTVAL; ALTER SEQUENCE items SET INCREMENT = 3",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "an implicit ordering depends on the session",
            steps: "CREATE SEQUENCE items START = 5 INCREMENT = 2",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "comments follow the renamed column owner",
            steps: "ALTER TABLE t RENAME TO u; COMMENT ON COLUMN u.id IS 'Item Number'",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "an unknown column cannot receive a comment",
            steps: "COMMENT ON COLUMN t.missing IS 'Unknown'",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a view comment must target a view",
            steps: "ALTER VIEW t SET COMMENT = 'Wrong kind'",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a snapshot would lose the source comment",
            steps: "CREATE TABLE u (id INT); COMMENT ON TABLE u IS 'Source'; CREATE TABLE v CLONE u",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a committed write can follow a rollback",
            steps: "START TRANSACTION; DELETE FROM t WHERE id = 1; ROLLBACK; BEGIN; INSERT INTO t VALUES (2); COMMIT",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "a transaction may not commit the caller's writes",
            steps: "COMMIT",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "an incomplete transaction cannot leak past the script",
            steps: "BEGIN TRANSACTION; INSERT INTO t VALUES (2)",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "table definition would implicitly commit on Snowflake",
            steps: "BEGIN; DROP TABLE t; ROLLBACK",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a clone cannot lose the source's NOT NULL constraint",
            steps: "CREATE TABLE u CLONE t",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "after a swap the old name accepts the other shape",
            steps: "CREATE TABLE u (x INT, y INT); ALTER TABLE t SWAP WITH u; INSERT INTO t VALUES (2, 3)",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "the old shape no longer fits after a swap",
            steps: "CREATE TABLE u (x INT, y INT); ALTER TABLE t SWAP WITH u; INSERT INTO t VALUES (2)",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a swap cannot invalidate a live view",
            steps: "CREATE TABLE u (x INT); CREATE VIEW v AS SELECT * FROM u; ALTER TABLE t SWAP WITH u",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "the new name accepts the original shape",
            steps: "ALTER TABLE t RENAME TO u; INSERT INTO u VALUES (2)",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "the old name no longer exists",
            steps: "ALTER TABLE t RENAME TO u; INSERT INTO t VALUES (2)",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "LIKE cannot drop a NOT NULL constraint after rename",
            steps: "ALTER TABLE t RENAME TO u; CREATE TABLE t LIKE u",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "reusing a name does not reuse the old column count",
            steps: "DROP TABLE t; CREATE TABLE t (a INT, b INT); INSERT INTO t VALUES (2)",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a snapshot survives dropping the source",
            steps: "CREATE TABLE u AS SELECT * FROM t; DROP TABLE t; INSERT INTO u VALUES (2)",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "a live view depends on its base table",
            steps: "CREATE VIEW v AS SELECT * FROM t; DROP TABLE t",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "dropping the renamed view releases the base table",
            steps: "CREATE VIEW v AS SELECT * FROM t; ALTER VIEW v RENAME TO u; DROP VIEW u; DROP TABLE t",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "writes cannot target views",
            steps: "CREATE VIEW v AS SELECT * FROM t; DELETE FROM v WHERE id = 1",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "the script cannot read undeclared tables",
            steps: "CREATE TABLE u AS SELECT * FROM existing",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a rename cannot overwrite a table",
            steps: "CREATE TABLE u (x INT); ALTER TABLE t RENAME TO u",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "the object kind must match",
            steps: "DROP VIEW t",
            expected_converted: false,
        },
    ];
    let setup = "CREATE TABLE t (id INT NOT NULL); INSERT INTO t VALUES (1)";
    for test_case in test_cases {
        let sql = format!("{setup}; {}", test_case.steps);
        assert_eq!(
            local_script(&sql, sql.split(';').count()).is_some(),
            test_case.expected_converted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_stage_when_reopened_then_the_second_connection_can_load_and_remove_the_file() {
    let test_cases = [
        StageReplayTestCase {
            description: "the direct load preserves both signed pairs",
            probe: "SELECT string_agg(id || ':' || units, ',' ORDER BY id) FROM direct_load",
            expected_value: "2:11,7:-3",
        },
        StageReplayTestCase {
            description: "the projected load exchanges the columns",
            probe: "SELECT string_agg(id || ':' || units, ',' ORDER BY id) FROM swapped",
            expected_value: "-3:7,11:2",
        },
    ];
    let first = "CREATE STAGE inbox DIRECTORY = (ENABLE = TRUE); CREATE TABLE orders (id INT, units INT); INSERT INTO orders VALUES (7, -3); INSERT INTO orders VALUES (2, 11); COPY INTO @inbox/rows FROM orders FILE_FORMAT = (TYPE = CSV COMPRESSION = NONE) SINGLE = TRUE; ALTER STAGE inbox SET COMMENT = 'New Files'; ALTER STAGE INBOX RENAME TO archive";
    let sql = format!(
        "{first}; CREATE TABLE direct_load (id INT, units INT); CREATE TABLE swapped (id INT, units INT); COPY INTO direct_load FROM @archive; COPY INTO swapped FROM (SELECT $2::INT, $1::INT FROM @archive); REMOVE @archive/rows"
    );
    let script = stage_script(&sql, sql.split(';').count()).expect("closed script");
    let (write, read) = script.split_at(first.split(';').count());
    let directory = tempfile::tempdir().expect("temporary database");
    let path = directory.path().join("files.db");
    let open = || duckdb::Connection::open(&path).expect("open database");
    open().execute_batch(&write.join("; ")).expect("stage file");
    let second = open();
    let listing = format!(
        "SELECT path || ':' || size_bytes || ':' || comment FROM {STAGE_SCHEMA}.stage_archive CROSS JOIN duckdb_tables() WHERE schema_name = '{STAGE_SCHEMA}' AND table_name = 'stage_archive'"
    );
    let file: String = second
        .query_row(&listing, [], |row| row.get(0))
        .expect("list file");
    second
        .execute_batch(&read.join("; "))
        .expect("load and remove");
    drop(second);
    let reopened = open();
    let remaining: i64 = reopened
        .query_row(
            &format!("SELECT count(*) FROM {STAGE_SCHEMA}.stage_archive"),
            [],
            |row| row.get(0),
        )
        .expect("list after removal");
    for test_case in test_cases {
        let rows: String = reopened
            .query_row(test_case.probe, [], |row| row.get(0))
            .expect("read destination");
        assert_eq!(
            (file.as_str(), remaining, rows.as_str()),
            ("rows:10:New Files", 0, test_case.expected_value),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_stage_schema_when_it_exists_then_no_statement_mutates_the_database() {
    let test_cases = [
        StageReplayTestCase {
            description: "an earlier table creation never ran",
            probe: "SELECT count(*)::VARCHAR FROM duckdb_tables() WHERE lower(table_name) = 'orders'",
            expected_value: "0",
        },
        StageReplayTestCase {
            description: "the existing store remains intact",
            probe: "SELECT marker FROM stage_inbox",
            expected_value: "original",
        },
    ];
    let script = stage_script(
        "CREATE TABLE orders (id INT, units INT); CREATE STAGE inbox; DROP STAGE inbox",
        3,
    )
    .expect("stage script");
    let db = duckdb::Connection::open_in_memory().expect("database");
    db.execute_batch(&format!("CREATE SCHEMA {STAGE_SCHEMA}; CREATE TABLE {STAGE_SCHEMA}.stage_inbox AS SELECT 'original' AS marker")).expect("existing store");
    db.execute_batch(&script.join("; "))
        .expect_err("schema collision");
    db.execute_batch(&format!("SET schema = '{STAGE_SCHEMA}'"))
        .expect("read existing store");
    for test_case in test_cases {
        let value: String = db
            .query_row(test_case.probe, [], |row| row.get(0))
            .expect("read unchanged database");
        assert_eq!(value, test_case.expected_value, "{}", test_case.description);
    }
}

#[test]
fn given_a_stage_script_when_a_name_changes_then_only_local_objects_are_writable() {
    let test_cases = [
        LocalScriptTestCase {
            description: "drop uses the new name",
            steps: "ALTER STAGE inbox RENAME TO archive; DROP STAGE archive",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "a second session can still read the renamed stage",
            steps: "ALTER STAGE inbox RENAME TO archive",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "dropping one stage leaves the other persistent",
            steps: "CREATE STAGE archive; DROP STAGE inbox",
            expected_converted: true,
        },
        LocalScriptTestCase {
            description: "a local listing cannot reproduce Snowflake file metadata",
            steps: "LIST @inbox",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a repeat load may be skipped",
            steps: "CREATE TABLE t (a INT, b INT); INSERT INTO t VALUES (2, 9); COPY INTO @inbox/rows FROM t FILE_FORMAT = (TYPE = CSV COMPRESSION = NONE) SINGLE = TRUE; TRUNCATE TABLE t; COPY INTO t FROM @inbox; COPY INTO t FROM @inbox",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "an unknown stage cannot be dropped",
            steps: "DROP STAGE other",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "the old name is gone",
            steps: "ALTER STAGE inbox RENAME TO archive; DROP STAGE inbox",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "renaming cannot overwrite another stage",
            steps: "CREATE STAGE archive; ALTER STAGE inbox RENAME TO ARCHIVE",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a dropped stage cannot be altered",
            steps: "DROP STAGE inbox; ALTER STAGE inbox SET COMMENT = 'gone'",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "create or alter cannot replace existing files",
            steps: "CREATE OR ALTER STAGE inbox COMMENT = 'existing'; DROP STAGE inbox",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "external storage is outside local scripts",
            steps: "CREATE STAGE external_data URL = 's3://example.invalid/files'",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a comment cannot be an expression",
            steps: "ALTER STAGE inbox SET COMMENT = 'a' || 'b'; DROP STAGE inbox",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a named file format needs a reader",
            steps: "CREATE FILE FORMAT csv_in TYPE = CSV; DROP STAGE inbox",
            expected_converted: false,
        },
    ];
    for test_case in test_cases {
        let sql = format!("CREATE STAGE inbox; {}", test_case.steps);
        assert_eq!(
            stage_script(&sql, sql.split(';').count()).is_some(),
            test_case.expected_converted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_integers_when_replaying_an_update_then_only_the_matching_row_changes() {
    let test_cases = [
        SnowflakeReplayTestCase {
            description: "an integer beyond 32 bits replaces NULL",
            statement: "UPDATE orders SET units = 2147483648 WHERE id = 1",
            expected_count: 1,
            expected_first: "2147483648",
        },
        SnowflakeReplayTestCase {
            description: "a missing id reports zero and leaves NULL intact",
            statement: "UPDATE orders SET units = 7 WHERE id = 3",
            expected_count: 0,
            expected_first: "empty",
        },
    ];
    let setup = [
        "CREATE TABLE orders(id INT, units INT)",
        "INSERT INTO orders VALUES (1, NULL)",
        "INSERT INTO orders VALUES (2, -3)",
    ]
    .map(|sql| local_sql(sql).expect("local setup"));
    let probes = ["SELECT coalesce(units::VARCHAR, 'empty') FROM orders ORDER BY id".to_owned()];
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last_on_asc_first_on_desc".to_owned(),
    };
    for test_case in test_cases {
        let statements = [local_sql(test_case.statement).expect("local update")];
        let replay =
            replay_effect((&setup, &statements, &probes), &settings).expect("local replay");
        assert_eq!(
            replay.outcomes,
            [ReplayedStatement::Counted(test_case.expected_count)],
            "{}",
            test_case.description
        );
        for (reading, first) in [
            (&replay.before, "empty"),
            (&replay.after, test_case.expected_first),
        ] {
            let rows = reading[0].batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .expect("text probe");
            assert_eq!(
                (rows.len(), rows.value(0), rows.value(1)),
                (2, first, "-3"),
                "{}",
                test_case.description
            );
        }
    }
}

#[test]
fn given_a_databricks_replace_whose_insert_fails_when_replayed_then_the_table_keeps_the_rows_it_deleted()
 {
    let test_cases = [
        ReplaceReplayTestCase {
            description: "a NULL into the NOT NULL column fails the insert, so the delete is undone",
            query_rows: "(1, 'new'), (NULL, 'bad')",
            expected_outcome: "Raised(\"Constraint Error",
            expected_rows: "1:x,2:y",
        },
        ReplaceReplayTestCase {
            description: "a query the table takes replaces the matching row and counts the rows it inserts",
            query_rows: "(1, 'new'), (5, 'add')",
            expected_outcome: "Counted(2)",
            expected_rows: "1:new,2:y,5:add",
        },
    ];
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last_on_asc_first_on_desc".to_owned(),
    };
    let probe = ["SELECT string_agg(a || ':' || b, ',' ORDER BY a) AS r FROM t".to_owned()];
    for test_case in test_cases {
        let setup = [
            "CREATE TABLE t (a INT NOT NULL, b STRING)".to_owned(),
            "INSERT INTO t VALUES (1, 'x'), (2, 'y')".to_owned(),
            "CREATE TABLE u (a INT, b STRING)".to_owned(),
            format!("INSERT INTO u VALUES {}", test_case.query_rows),
        ];
        let statements = ["INSERT INTO t REPLACE USING (a) SELECT * FROM u".to_owned()];
        let converted = analyze_effect((&setup, &statements), &[], false)
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));

        let replay = replay_effect((&converted.setup, &converted.statements, &probe), &settings)
            .unwrap_or_else(|error| panic!("{}: {error}", test_case.description));

        let outcome = format!("{:?}", replay.outcomes[0]);
        let rows = replay.after[0].batches[0].column(0);
        let rows = rows
            .as_any()
            .downcast_ref::<StringArray>()
            .expect("the probe reads text");
        assert_eq!(
            (
                outcome.starts_with(test_case.expected_outcome),
                rows.value(0)
            ),
            (true, test_case.expected_rows),
            "{}: {outcome}",
            test_case.description
        );
    }
}

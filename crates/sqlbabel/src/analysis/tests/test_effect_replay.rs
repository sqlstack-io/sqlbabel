use arrow::array::{Array, StringArray};
use sqlbabel_convert::databricks::analysis::main::analyze_effect::analyze_effect;
use sqlbabel_evidence::replay::main::replay_effect::replay_effect;
use sqlbabel_evidence::replay::models::{ReplaySettings, ReplayedStatement};

use crate::analysis::_helpers::snowflake_conversion::local_sql;
use crate::analysis::main::local_script::local_script;
use crate::analysis::main::stage_script::stage_script;
use crate::analysis::tests::test_types::{
    LocalScriptTestCase, ReplaceReplayTestCase, SnowflakeReplayTestCase, StageReplayTestCase,
};

#[test]
fn given_a_local_script_when_a_relation_changes_then_only_its_current_shape_is_writable() {
    let test_cases = [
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
fn given_a_stage_when_renamed_then_its_files_and_comment_follow_the_new_name() {
    let test_cases = [
        StageReplayTestCase {
            description: "the renamed stage retains the bytes and derives their size",
            probe: "SELECT path || ':' || decode(content) || ':' || size_bytes FROM temp.main.\"stage:ARCHIVE\"",
            expected_value: "part.csv:7,-3:4",
        },
        StageReplayTestCase {
            description: "only the new name exists and the comment keeps its case",
            probe: "SELECT table_name || ':' || comment FROM duckdb_tables() WHERE temporary",
            expected_value: "stage:ARCHIVE:New Files",
        },
    ];
    let sql = "CREATE STAGE inbox DIRECTORY = (ENABLE = TRUE); ALTER STAGE inbox SET COMMENT = 'New Files'; ALTER STAGE INBOX RENAME TO archive";
    let mut setup = stage_script(sql, 3).expect("closed stage script");
    setup.insert(
        1,
        "INSERT INTO temp.main.\"stage:INBOX\" VALUES ('part.csv', '7,-3')".to_owned(),
    );
    let settings = ReplaySettings {
        time_zone: "UTC".to_owned(),
        null_order: "nulls_last_on_asc_first_on_desc".to_owned(),
    };
    for test_case in test_cases {
        let probes = [test_case.probe.to_owned()];
        let replay = replay_effect((&setup, &[], &probes), &settings).expect("read renamed stage");
        let rows = replay.after[0].batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<StringArray>()
            .expect("stage contents");
        assert_eq!(
            (rows.len(), rows.value(0)),
            (1, test_case.expected_value),
            "{}",
            test_case.description
        );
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
            steps: "CREATE OR ALTER STAGE inbox COMMENT = 'existing'",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "external storage is outside local scripts",
            steps: "CREATE STAGE external_data URL = 's3://example.invalid/files'",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a comment cannot be an expression",
            steps: "ALTER STAGE inbox SET COMMENT = 'a' || 'b'",
            expected_converted: false,
        },
        LocalScriptTestCase {
            description: "a named file format needs a reader",
            steps: "CREATE FILE FORMAT csv_in TYPE = CSV",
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

use arrow::array::{Array, StringArray};
use sqlbabel_convert::databricks::analysis::main::analyze_effect::analyze_effect;
use sqlbabel_evidence::replay::main::replay_effect::replay_effect;
use sqlbabel_evidence::replay::models::ReplaySettings;

use crate::analysis::tests::test_types::ReplaceReplayTestCase;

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

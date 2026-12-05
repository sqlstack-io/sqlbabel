use crate::analysis::tests::helpers::{databricks_call_nodes, miscounted_calls, sqlite_call_nodes};
use crate::analysis::tests::test_types::WrittenCallsTestCase;

#[test]
fn given_the_replay_corpus_when_recording_calls_as_written_then_every_call_node_is_recorded_once() {
    let test_cases = [
        WrittenCallsTestCase {
            description: "SQLite: calls in lambdas, windows, subqueries and nested calls are all recorded",
            evidence_root: "SQLBABEL_EVIDENCE_ROOT_SQLITE",
            dialect: "sqlite",
            call_nodes: sqlite_call_nodes,
            expected_miscounted: &[],
        },
        WrittenCallsTestCase {
            description: "Databricks: calls in lambdas, windows, subqueries and nested calls are all recorded",
            evidence_root: "SQLBABEL_EVIDENCE_ROOT_DATABRICKS",
            dialect: "databricks",
            call_nodes: databricks_call_nodes,
            expected_miscounted: &[],
        },
    ];

    for test_case in test_cases {
        let (recorded, miscounted) = miscounted_calls(
            (test_case.evidence_root, test_case.dialect),
            test_case.call_nodes,
        );

        assert!(
            recorded > 0,
            "{}: the corpus records calls",
            test_case.description
        );
        assert_eq!(
            miscounted, test_case.expected_miscounted,
            "{}",
            test_case.description
        );
    }
}

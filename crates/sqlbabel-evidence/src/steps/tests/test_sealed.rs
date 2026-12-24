use std::collections::BTreeMap;

use crate::steps::_helpers::proven::proven;
use crate::steps::main::sealed::sealed;
use crate::steps::models::ProofRun;
use crate::steps::tests::test_types::SealedTestCase;

const MUTATIONS: &[&str] = &["unsigned divisor", "dropped guard", "wrong rounding"];

/// Every file a complete run of three mutations and DuckDB 2.0.0 and 2.0.1 writes.
const RUN_FILES: &[(&str, &str)] = &[
    ("inputs.jsonl", "[2, 2]\n[null, 1]\n"),
    ("lowering.sql", "a / b"),
    ("duckdb.sql", "CASE WHEN b = 0 THEN NULL ELSE a / b END"),
    ("writer.jsonl", "[\"1\"]\n[null]\n"),
    ("duckdb-2.0.0.jsonl", "[\"1\"]\n[null]\n"),
    ("duckdb-2.0.1.jsonl", "[\"1\"]\n[null]\n"),
    ("mutation-0.sql", "a / b + 0"),
    ("mutation-0.jsonl", "[\"0\"]\n[null]\n"),
    ("mutation-1.sql", "a / b + 1"),
    ("mutation-1.jsonl", "[\"2\"]\n[null]\n"),
    ("mutation-2.sql", "a / b + 2"),
    ("mutation-2.jsonl", "[\"3\"]\n[null]\n"),
];

#[test]
fn given_a_prover_run_when_sealing_then_only_a_run_of_every_duckdb_version_the_warehouse_and_each_mutation_proves_the_step()
 {
    let test_cases = [
        SealedTestCase {
            description: "a complete run",
            skipped: &[],
            engine: "ClickHouse 26.1.12.23",
            mutations: MUTATIONS,
            expected_reason: None,
        },
        SealedTestCase {
            description: "a run that never wrote the step's DuckDB lowering",
            skipped: &["duckdb.sql"],
            engine: "ClickHouse 26.1.12.23",
            mutations: MUTATIONS,
            expected_reason: Some("duckdb.sql: No such file or directory (os error 2)"),
        },
        SealedTestCase {
            description: "a pinned DuckDB version that never ran",
            skipped: &["duckdb-2.0.1.jsonl"],
            engine: "ClickHouse 26.1.12.23",
            mutations: MUTATIONS,
            expected_reason: Some("duckdb-2.0.1.jsonl: No such file or directory (os error 2)"),
        },
        SealedTestCase {
            description: "the writer's lowering never ran on the warehouse",
            skipped: &["writer.jsonl"],
            engine: "",
            mutations: MUTATIONS,
            expected_reason: Some("the writer's lowering has not run on a warehouse"),
        },
        SealedTestCase {
            description: "a warehouse named but its results missing",
            skipped: &["writer.jsonl"],
            engine: "ClickHouse 26.1.12.23",
            mutations: MUTATIONS,
            expected_reason: Some("writer.jsonl: No such file or directory (os error 2)"),
        },
        SealedTestCase {
            description: "a mutation that never ran",
            skipped: &["mutation-2.jsonl"],
            engine: "ClickHouse 26.1.12.23",
            mutations: MUTATIONS,
            expected_reason: Some("mutation-2.jsonl: No such file or directory (os error 2)"),
        },
        SealedTestCase {
            description: "a mutation left out of the run",
            skipped: &[],
            engine: "ClickHouse 26.1.12.23",
            mutations: &MUTATIONS[..2],
            expected_reason: Some("the proof needs at least 3 distinct mutations"),
        },
    ];
    for test_case in test_cases {
        let dir = tempfile::tempdir().expect("temporary directory");
        RUN_FILES
            .iter()
            .filter(|(name, _)| !test_case.skipped.contains(name))
            .for_each(|(name, text)| {
                std::fs::write(dir.path().join(name), text).expect("the run file is written");
            });
        let run = ProofRun {
            step: "test.pair".to_owned(),
            writer: "clickhouse".to_owned(),
            duckdb: vec!["2.0.0".to_owned(), "2.0.1".to_owned()],
            mutations: test_case
                .mutations
                .iter()
                .map(|m| (*m).to_owned())
                .collect(),
            engine: test_case.engine.to_owned(),
            settings: BTreeMap::new(),
        };
        let reason: Option<String> = sealed(dir.path(), &run).err();
        let checked: Option<String> = proven(dir.path(), ("test.pair", "clickhouse")).err();
        assert_eq!(
            (reason.as_deref(), checked.is_none()),
            (
                test_case.expected_reason,
                test_case.expected_reason.is_none()
            ),
            "{}",
            test_case.description
        );
    }
}

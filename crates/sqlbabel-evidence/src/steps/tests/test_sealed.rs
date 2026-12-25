use std::collections::BTreeMap;

use crate::steps::_helpers::proven::proven;
use crate::steps::main::sealed::sealed;
use crate::steps::models::ProofRun;
use crate::steps::tests::test_types::{GuardedSealTestCase, SealedTestCase};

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

/// The guard of the guarded runs, and the message its lowering raises.
const ZERO_DIVISOR: (&str, &str) = ("zero divisor", "sqlbabel:100#?: Division by zero");
const RAISES: &str = "{\"error\":\"Runtime error: sqlbabel:100#?: Division by zero\"}\n";
const OTHER_ERROR: &str = "{\"error\":\"Conversion error: out of range\"}\n";
/// The runs a warehouse that names them records: one answered fresh, one whose history did not say.
const RUNS: &str = "{\"query\":\"writer.run.sql\",\"id_sha256\":\"aa\",\"cached\":false}\n{\"query\":\"mutation-0.run.sql\",\"id_sha256\":\"bb\",\"cached\":null}\n";
/// The same runs, the second answered from the warehouse's cache.
const CACHED_RUNS: &str = "{\"query\":\"writer.run.sql\",\"id_sha256\":\"aa\",\"cached\":false}\n{\"query\":\"mutation-0.run.sql\",\"id_sha256\":\"bb\",\"cached\":true}\n";

/// The guard files a complete guarded run writes beside [`RUN_FILES`]: a row firing the guard, then a near miss.
const GUARD_FILES: &[(&str, &str)] = &[
    (
        "guards.jsonl",
        "{\"guard\":\"zero divisor\",\"row\":[\"1\",\"0\"]}\n{\"guard\":null,\"row\":[\"0\",\"1\"]}\n",
    ),
    (
        "duckdb-2.0.0.guards.jsonl",
        "{\"raised\":\"zero divisor\"}\n{\"value\":\"0\"}\n",
    ),
    (
        "duckdb-2.0.1.guards.jsonl",
        "{\"raised\":\"zero divisor\"}\n{\"value\":\"0\"}\n",
    ),
    ("writer.guard-0.jsonl", RAISES),
    ("writer.guard-1.jsonl", "[\"0\"]\n"),
    ("mutation-0.guard-0.jsonl", RAISES),
    ("mutation-0.guard-1.jsonl", "[\"0\"]\n"),
    ("mutation-1.guard-0.jsonl", RAISES),
    ("mutation-1.guard-1.jsonl", "[\"0\"]\n"),
    ("mutation-2.guard-0.jsonl", RAISES),
    ("mutation-2.guard-1.jsonl", "[\"0\"]\n"),
];

#[test]
fn given_a_guarded_prover_run_when_sealing_then_each_guard_must_fire_where_its_rows_say_and_nowhere_else()
 {
    let test_cases = [
        GuardedSealTestCase {
            description: "a complete guarded run",
            files: &[],
            expected_reason: None,
        },
        GuardedSealTestCase {
            description: "a mutation that agrees on the inputs is killed by dropping the guard",
            files: &[
                ("mutation-1.jsonl", "[\"1\"]\n[null]\n"),
                ("mutation-1.guard-0.jsonl", "[\"0\"]\n"),
            ],
            expected_reason: None,
        },
        GuardedSealTestCase {
            description: "a mutation that agrees on the inputs and on every guard row",
            files: &[("mutation-1.jsonl", "[\"1\"]\n[null]\n")],
            expected_reason: Some("mutation `dropped guard` gives the proven results"),
        },
        GuardedSealTestCase {
            description: "a warehouse that names its runs, none from its cache",
            files: &[("runs.jsonl", RUNS)],
            expected_reason: None,
        },
        GuardedSealTestCase {
            description: "a warehouse that answered a query from its cache",
            files: &[("runs.jsonl", CACHED_RUNS)],
            expected_reason: Some(
                "runs.jsonl: the warehouse answered mutation-0.run.sql from its cache",
            ),
        },
        GuardedSealTestCase {
            description: "the writer raises something other than the guard",
            files: &[("writer.guard-0.jsonl", OTHER_ERROR)],
            expected_reason: Some("DuckDB 2.0.0's guard outcomes differ from the writer's"),
        },
        GuardedSealTestCase {
            description: "both engines raise on the near miss, so the guard fires too often",
            files: &[
                (
                    "duckdb-2.0.0.guards.jsonl",
                    "{\"raised\":\"zero divisor\"}\n{\"raised\":\"zero divisor\"}\n",
                ),
                (
                    "duckdb-2.0.1.guards.jsonl",
                    "{\"raised\":\"zero divisor\"}\n{\"raised\":\"zero divisor\"}\n",
                ),
                ("writer.guard-1.jsonl", RAISES),
            ],
            expected_reason: Some(
                "near-miss guard row 1 must give a value, not Raised(Some(\"zero divisor\"))",
            ),
        },
        GuardedSealTestCase {
            description: "guard rows without a near miss",
            files: &[
                (
                    "guards.jsonl",
                    "{\"guard\":\"zero divisor\",\"row\":[\"1\",\"0\"]}\n",
                ),
                (
                    "duckdb-2.0.0.guards.jsonl",
                    "{\"raised\":\"zero divisor\"}\n",
                ),
                (
                    "duckdb-2.0.1.guards.jsonl",
                    "{\"raised\":\"zero divisor\"}\n",
                ),
            ],
            expected_reason: Some("no guard row is a near miss that must give a value"),
        },
    ];
    for test_case in test_cases {
        let dir = tempfile::tempdir().expect("temporary directory");
        for (name, text) in RUN_FILES.iter().chain(GUARD_FILES).chain(test_case.files) {
            std::fs::write(dir.path().join(name), text).expect("the run file is written");
        }
        let run = ProofRun {
            step: "test.pair".to_owned(),
            writer: "clickhouse".to_owned(),
            duckdb: vec!["2.0.0".to_owned(), "2.0.1".to_owned()],
            mutations: MUTATIONS.iter().map(|m| (*m).to_owned()).collect(),
            engine: "ClickHouse 26.1.12.23".to_owned(),
            settings: BTreeMap::new(),
            guards: BTreeMap::from([(ZERO_DIVISOR.0.to_owned(), ZERO_DIVISOR.1.to_owned())]),
            class: None,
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
            guards: BTreeMap::new(),
            class: None,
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

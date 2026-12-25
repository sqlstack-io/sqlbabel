use crate::steps::main::step_problems::step_problems;
use crate::steps::tests::helpers::{
    changed_duckdb, changed_guards, changed_lowering, changed_settings, no_lowering,
    proven_lowering, wrote_valid_proof,
};
use crate::steps::tests::test_types::{BoundLoweringTestCase, StepProblemsTestCase};

const REFUSED: &str = "[[refusal]]\nstep = \"test.double\"\nreason = \"no lowering yet\"\n";
const WRITERS: &[&str] = &["bigquery", "clickhouse", "databricks"];

#[test]
fn given_step_evidence_when_checking_step_proofs_then_every_registered_step_needs_a_proof_or_refusal_per_writer()
 {
    let test_cases = [
        StepProblemsTestCase {
            description: "no evidence for a registered step",
            files: &[],
            expected_problems: vec![
                "bigquery: test.double is neither proven nor refused",
                "clickhouse: test.double is neither proven nor refused",
                "databricks: test.double is neither proven nor refused",
            ],
        },
        StepProblemsTestCase {
            description: "refused by every writer",
            files: &[
                ("steps/bigquery/refusals.toml", REFUSED),
                ("steps/clickhouse/refusals.toml", REFUSED),
                ("steps/databricks/refusals.toml", REFUSED),
            ],
            expected_problems: vec![],
        },
        StepProblemsTestCase {
            description: "a proof that fails its check, a proof of an unregistered step and a refusal both proven and refused",
            files: &[
                ("steps/bigquery/refusals.toml", REFUSED),
                ("steps/bigquery/test.double/receipt.json", "{}"),
                ("steps/clickhouse/test.double/receipt.json", "{}"),
                ("steps/databricks/refusals.toml", REFUSED),
                ("steps/databricks/test.gone/receipt.json", "{}"),
            ],
            expected_problems: vec![
                "bigquery: test.double is both proven and refused",
                "clickhouse: test.double: receipt.json: missing field `format` at line 1 column 2",
                "databricks: test.gone is not a registered step",
            ],
        },
        StepProblemsTestCase {
            description: "a refusals file naming a step twice",
            files: &[
                (
                    "steps/bigquery/refusals.toml",
                    "[[refusal]]\nstep = \"test.double\"\nreason = \"a\"\n[[refusal]]\nstep = \"test.double\"\nreason = \"b\"\n",
                ),
                ("steps/clickhouse/refusals.toml", REFUSED),
                ("steps/databricks/refusals.toml", REFUSED),
            ],
            expected_problems: vec!["bigquery: refusals.toml names a step twice"],
        },
    ];
    for test_case in test_cases {
        let evidence = tempfile::tempdir().expect("temporary directory");
        for (path, text) in test_case.files {
            let path = evidence.path().join(path);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("directory");
            std::fs::write(path, text).expect("the file is written");
        }
        let problems = step_problems(evidence.path(), (&["test.double"], WRITERS), no_lowering);
        assert_eq!(
            problems, test_case.expected_problems,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_valid_proof_when_the_writer_lowering_changes_then_the_proof_no_longer_counts() {
    let test_cases = [
        BoundLoweringTestCase {
            description: "the writer still lowers the step as proven",
            lowering: proven_lowering,
            expected_problems: vec![],
        },
        BoundLoweringTestCase {
            description: "the writer now lowers the step differently",
            lowering: changed_lowering,
            expected_problems: vec![
                "clickhouse: test.pair's proof is of a lowering other than the writer's current one",
            ],
        },
        BoundLoweringTestCase {
            description: "the writer now lowers the step under another setting",
            lowering: changed_settings,
            expected_problems: vec![
                "clickhouse: test.pair's proof ran under settings other than the writer's current ones",
            ],
        },
        BoundLoweringTestCase {
            description: "the step's DuckDB block now writes another lowering",
            lowering: changed_duckdb,
            expected_problems: vec![
                "clickhouse: test.pair's proof is of a DuckDB lowering other than the step's current one",
            ],
        },
        BoundLoweringTestCase {
            description: "the step now carries a guard its proof never fired",
            lowering: changed_guards,
            expected_problems: vec![
                "clickhouse: test.pair's proof ran guards other than the step's current ones",
            ],
        },
        BoundLoweringTestCase {
            description: "the writer no longer lowers the step",
            lowering: no_lowering,
            expected_problems: vec![
                "clickhouse: test.pair is proven, but the writer has no lowering of it",
            ],
        },
    ];
    for test_case in test_cases {
        let evidence = tempfile::tempdir().expect("temporary directory");
        wrote_valid_proof(&evidence.path().join("steps/clickhouse/test.pair"));
        let problems = step_problems(
            evidence.path(),
            (&["test.pair"], &["clickhouse"]),
            test_case.lowering,
        );
        assert_eq!(
            problems, test_case.expected_problems,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_refused_step_when_the_writer_lowers_it_then_the_refusal_no_longer_counts() {
    let test_cases = [
        BoundLoweringTestCase {
            description: "the writer has no lowering of the step it refuses",
            lowering: no_lowering,
            expected_problems: vec![],
        },
        BoundLoweringTestCase {
            description: "the writer lowers a step its evidence refuses, so nothing proves what it emits",
            lowering: proven_lowering,
            expected_problems: vec!["clickhouse: test.double is refused, but the writer lowers it"],
        },
    ];
    for test_case in test_cases {
        let evidence = tempfile::tempdir().expect("temporary directory");
        let path = evidence.path().join("steps/clickhouse/refusals.toml");
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("directory");
        std::fs::write(path, REFUSED).expect("the file is written");
        let problems = step_problems(
            evidence.path(),
            (&["test.double"], &["clickhouse"]),
            test_case.lowering,
        );
        assert_eq!(
            problems, test_case.expected_problems,
            "{}",
            test_case.description
        );
    }
}

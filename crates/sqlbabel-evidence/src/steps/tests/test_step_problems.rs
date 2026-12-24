use crate::steps::main::step_problems::step_problems;
use crate::steps::tests::test_types::StepProblemsTestCase;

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
        let problems = step_problems(evidence.path(), (&["test.double"], WRITERS));
        assert_eq!(
            problems, test_case.expected_problems,
            "{}",
            test_case.description
        );
    }
}

use crate::steps::main::step_problems::step_problems;
use crate::steps::models::CurrentSteps;
use crate::steps::tests::helpers::{
    changed_duckdb, changed_guards, changed_lowering, changed_settings, fixed, no_class,
    no_lowering, one_class, proven_lowering, revised_division, wrote_valid_proof,
};
use crate::steps::tests::test_types::{
    BoundLoweringTestCase, StepProblemsTestCase, TypedProblemsTestCase,
};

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
        let problems = step_problems(
            evidence.path(),
            (&["test.double"], WRITERS),
            &fixed(no_lowering),
        );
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
            &fixed(test_case.lowering),
        );
        assert_eq!(
            problems, test_case.expected_problems,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_revised_proof_when_checking_lowerings_then_only_the_new_proof_counts() {
    let test_cases = [
        BoundLoweringTestCase {
            description: "the current proof covers the changed lowering",
            lowering: changed_lowering,
            expected_problems: vec![],
        },
        BoundLoweringTestCase {
            description: "the original proof cannot cover the previous lowering",
            lowering: proven_lowering,
            expected_problems: vec![
                "clickhouse: test.pair's proof is of a lowering other than the writer's current one",
            ],
        },
    ];
    for test_case in test_cases {
        let evidence = tempfile::tempdir().expect("temporary directory");
        revised_division(&evidence.path().join("steps/clickhouse/test.pair"));
        let problems = step_problems(
            evidence.path(),
            (&["test.pair"], &["clickhouse"]),
            &fixed(test_case.lowering),
        );
        assert_eq!(
            problems, test_case.expected_problems,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_broken_revision_when_the_original_still_matches_then_the_check_fails() {
    let test_cases = [
        StepProblemsTestCase {
            description: "the revision was not sealed",
            files: &[("receipts/1/writer.jsonl", "[]")],
            expected_problems: vec![
                "clickhouse: test.pair: writer.jsonl does not have the hash its receipt records",
            ],
        },
        StepProblemsTestCase {
            description: "the original inputs changed",
            files: &[("inputs.jsonl", "[]")],
            expected_problems: vec![
                "clickhouse: test.pair: proof revision does not match the previous inputs",
            ],
        },
        StepProblemsTestCase {
            description: "the revision cites changed inputs that the original never sealed",
            files: &[
                ("inputs.jsonl", "[]"),
                (
                    "receipts/1/revision.json",
                    r#"{"supersedes":"4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945","reason":"Guard zero divisors"}"#,
                ),
            ],
            expected_problems: vec![
                "clickhouse: test.pair: inputs.jsonl does not have the hash its receipt records",
            ],
        },
    ];
    for test_case in test_cases {
        let evidence = tempfile::tempdir().expect("temporary directory");
        let dir = evidence.path().join("steps/clickhouse/test.pair");
        revised_division(&dir);
        for (name, text) in test_case.files {
            std::fs::write(dir.join(name), text).expect("change evidence");
        }
        let problems = step_problems(
            evidence.path(),
            (&["test.pair"], &["clickhouse"]),
            &fixed(proven_lowering),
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
            &fixed(test_case.lowering),
        );
        assert_eq!(
            problems, test_case.expected_problems,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_typed_step_evidence_when_checking_then_each_class_directory_must_be_current_complete_and_sites_proven()
 {
    let refused = "[[refusal]]\nstep = \"test.typed\"\nreason = \"no NUMBER lowering\"\n";
    let test_cases = [
        TypedProblemsTestCase {
            description: "a writer with classes and no proof directory",
            classes: one_class,
            files: vec![],
            expected_problems: vec!["databricks: test.typed is neither proven nor refused"],
        },
        TypedProblemsTestCase {
            description: "a refusal by a writer that lowers no tuple",
            classes: no_class,
            files: vec![("steps/databricks/refusals.toml", refused)],
            expected_problems: vec![],
        },
        TypedProblemsTestCase {
            description: "a refusal by a writer that lowers some tuple",
            classes: one_class,
            files: vec![("steps/databricks/refusals.toml", refused)],
            expected_problems: vec!["databricks: test.typed is refused, but the writer lowers it"],
        },
        TypedProblemsTestCase {
            description: "a class directory of no current class",
            classes: one_class,
            files: vec![(
                "steps/databricks/test.typed/ffffffffffffffff/8_2-10_0/receipt.json",
                "{}",
            )],
            expected_problems: vec![
                "databricks: test.typed: class ffffffffffffffff has a proof directory the writer does not list",
                "databricks: test.typed: the writer lists class 0123456789abcdef, which has no proof",
                "databricks: test.typed: class ffffffffffffffff is not one of the step's current classes",
            ],
        },
        TypedProblemsTestCase {
            description: "a current class missing its member and holding another",
            classes: one_class,
            files: vec![(
                "steps/databricks/test.typed/0123456789abcdef/9_2-10_0/inputs.jsonl",
                "",
            )],
            expected_problems: vec![
                "databricks: test.typed: class 0123456789abcdef: 9_2-10_0 is not a member of the class",
                "databricks: test.typed: class 0123456789abcdef: member 8_2-10_0: receipt.json: No such file or directory (os error 2)",
            ],
        },
        TypedProblemsTestCase {
            description: "sites naming an unproven class and a class other than their own",
            classes: one_class,
            files: vec![
                ("steps/databricks/test.typed/other/x", ""),
                (
                    "steps/databricks/test.typed/sites.jsonl",
                    "{\"types\":\"number(8,2),number(10,0)\",\"class\":\"other\"}\n{\"types\":\"number(38,0),number(38,0)\",\"class\":\"0123456789abcdef\"}\n{\"types\":\"number(8,2),number(10,0)\",\"class\":\"0123456789abcdef\"}\n",
                ),
            ],
            expected_problems: vec![
                "databricks: test.typed: class other has a proof directory the writer does not list",
                "databricks: test.typed: the writer lists class 0123456789abcdef, which has no proof",
                "databricks: test.typed: class other is not one of the step's current classes",
                "databricks: test.typed: sites.jsonl puts number(8,2),number(10,0) in class other, not its current one",
                "databricks: test.typed: sites.jsonl puts number(38,0),number(38,0) in class 0123456789abcdef, not its current one",
                "databricks: test.typed: sites.jsonl names class 0123456789abcdef, which is not proven",
            ],
        },
    ];
    for test_case in test_cases {
        let evidence = tempfile::tempdir().expect("temporary directory");
        for (name, text) in &test_case.files {
            let path = evidence.path().join(name);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
            std::fs::write(path, text).expect("the file is written");
        }
        let current = CurrentSteps {
            lowering: no_lowering,
            classes: test_case.classes,
            listed: |_, _| vec!["0123456789abcdef".to_owned()],
        };
        let problems = step_problems(
            evidence.path(),
            (&["test.typed"], &["databricks"]),
            &current,
        );
        assert_eq!(
            problems, test_case.expected_problems,
            "{}",
            test_case.description
        );
    }
}

use crate::steps::models::StepReceipt;
use crate::steps::tests::helpers::{checked_reason, hashed};
use crate::steps::tests::test_types::ProvenTestCase;

#[test]
fn given_a_step_proof_directory_when_checking_it_then_only_matching_hashes_and_failing_mutations_prove_the_step()
 {
    let test_cases = [
        ProvenTestCase {
            description: "a valid proof",
            edited: |receipt| receipt,
            overwritten: &[],
            expected_reason: "",
        },
        ProvenTestCase {
            description: "a results file changed after the run",
            edited: |receipt| receipt,
            overwritten: &[("writer.jsonl", "[1]\n[0]\n")],
            expected_reason: "writer.jsonl does not have the hash",
        },
        ProvenTestCase {
            description: "a receipt edited after it was hashed",
            edited: |receipt| StepReceipt {
                engine: "ClickHouse 26.8".to_owned(),
                ..receipt
            },
            overwritten: &[],
            expected_reason: "receipt.json does not have the hash",
        },
        ProvenTestCase {
            description: "one DuckDB version disagreeing with the writer",
            edited: |mut receipt| {
                let other = receipt.mutations[0].results_sha256.clone();
                receipt.duckdb.insert("2.0.1".to_owned(), other);
                hashed(receipt)
            },
            overwritten: &[("duckdb-2.0.1.jsonl", "[0]\n")],
            expected_reason: "DuckDB 2.0.1's results differ",
        },
        ProvenTestCase {
            description: "only two mutations",
            edited: |mut receipt| {
                receipt.mutations.pop();
                hashed(receipt)
            },
            overwritten: &[],
            expected_reason: "at least 3 distinct mutations",
        },
        ProvenTestCase {
            description: "a mutation that gives the proven results",
            edited: |mut receipt| {
                receipt.mutations[1].results_sha256 = receipt.writer_results_sha256.clone();
                receipt.mutations[1].results = "writer.jsonl".to_owned();
                hashed(receipt)
            },
            overwritten: &[],
            expected_reason: "mutation `dropped guard` gives the proven results",
        },
        ProvenTestCase {
            description: "a proof of another writer",
            edited: |receipt| {
                hashed(StepReceipt {
                    writer: "databricks".to_owned(),
                    ..receipt
                })
            },
            overwritten: &[],
            expected_reason: "is not a sqlbabel-step-proof/1 proof of test.pair for clickhouse",
        },
        ProvenTestCase {
            description: "a file named outside the proof directory",
            edited: |mut receipt| {
                receipt.mutations[0].results = "../writer.jsonl".to_owned();
                hashed(receipt)
            },
            overwritten: &[],
            expected_reason: "outside its directory",
        },
    ];
    for test_case in test_cases {
        let reason = checked_reason(test_case.edited, test_case.overwritten).unwrap_or_default();
        assert_eq!(
            reason.is_empty(),
            test_case.expected_reason.is_empty(),
            "{}: {reason}",
            test_case.description
        );
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}

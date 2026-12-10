//! DuckDB effect cases verified against BigQuery's receipt of their conversion: only equal outcomes and equal table rows pass.

use serde_json::json;

use crate::bigquery::reverse::tests::helpers::{deleted, effect_answer, effect_verdict};
use crate::bigquery::reverse::tests::test_types::{FixedEffect, ReverseEffectTestCase};

const DELETE: FixedEffect = FixedEffect {
    statement: "DELETE FROM t WHERE a = 1",
    divergences: &[],
};
const OTHER: FixedEffect = FixedEffect {
    statement: "DELETE FROM t WHERE a = 1 AND TRUE",
    divergences: &[],
};
/// A conversion relying on BigQuery raising where a target row matches several source rows.
const RELYING: FixedEffect = FixedEffect {
    statement: "DELETE FROM t WHERE a = 1",
    divergences: &["update_match_raise"],
};

#[test]
fn given_a_duckdb_effect_case_and_bigquerys_receipt_of_its_conversion_when_verified_then_only_equal_outcomes_and_rows_pass()
 {
    let matched_twice = json!({
        "state": "FAILED",
        "bytes_billed": 0,
        "error": { "reason": "invalidQuery", "message": "UPDATE/MERGE must match at most one source row for each target row" },
    });
    let raised = json!({
        "state": "FAILED",
        "bytes_billed": 0,
        "error": { "reason": "invalidQuery", "message": "Table t is locked" },
    });
    let test_cases = [
        ReverseEffectTestCase {
            description: "equal count and rows, read in another order",
            recorded: &DELETE,
            answer: Some(effect_answer(
                deleted(1, (10_485_760, 1)),
                &["2", "1"],
                &["2"],
            )),
            verified: &DELETE,
            expected_verdict: "passed",
            expected_unreferenced: 0,
            expects: None,
        },
        ReverseEffectTestCase {
            description: "the row left differs",
            recorded: &DELETE,
            answer: Some(effect_answer(
                deleted(1, (10_485_760, 1)),
                &["1", "2"],
                &["1"],
            )),
            verified: &DELETE,
            expected_verdict: "failed",
            expected_unreferenced: 0,
            expects: None,
        },
        ReverseEffectTestCase {
            description: "a row is read twice",
            recorded: &DELETE,
            answer: Some(effect_answer(
                deleted(1, (10_485_760, 1)),
                &["1", "2", "2"],
                &["2"],
            )),
            verified: &DELETE,
            expected_verdict: "failed",
            expected_unreferenced: 0,
            expects: None,
        },
        ReverseEffectTestCase {
            description: "BigQuery affected another count",
            recorded: &DELETE,
            answer: Some(effect_answer(
                deleted(2, (10_485_760, 1)),
                &["1", "2"],
                &["2"],
            )),
            verified: &DELETE,
            expected_verdict: "failed",
            expected_unreferenced: 0,
            expects: None,
        },
        ReverseEffectTestCase {
            description: "BigQuery raised where DuckDB completed",
            recorded: &DELETE,
            answer: Some(effect_answer(raised.clone(), &["1", "2"], &["1", "2"])),
            verified: &DELETE,
            expected_verdict: "failed",
            expected_unreferenced: 0,
            expects: None,
        },
        ReverseEffectTestCase {
            description: "a statement reading two tables billed 10 MB for each",
            recorded: &DELETE,
            answer: Some(effect_answer(
                deleted(1, (20_971_520, 2)),
                &["1", "2"],
                &["2"],
            )),
            verified: &DELETE,
            expected_verdict: "passed",
            expected_unreferenced: 0,
            expects: None,
        },
        ReverseEffectTestCase {
            description: "the statement billed past the cap",
            recorded: &DELETE,
            answer: Some(effect_answer(
                deleted(1, (10_485_761, 1)),
                &["1", "2"],
                &["2"],
            )),
            verified: &DELETE,
            expected_verdict: "pending",
            expected_unreferenced: 0,
            expects: None,
        },
        ReverseEffectTestCase {
            description: "nothing recorded",
            recorded: &DELETE,
            answer: None,
            verified: &DELETE,
            expected_verdict: "pending",
            expected_unreferenced: 0,
            expects: None,
        },
        ReverseEffectTestCase {
            description: "the conversion changed since it was recorded",
            recorded: &DELETE,
            answer: Some(effect_answer(
                deleted(1, (10_485_760, 1)),
                &["1", "2"],
                &["2"],
            )),
            verified: &OTHER,
            expected_verdict: "pending",
            expected_unreferenced: 2,
            expects: None,
        },
        ReverseEffectTestCase {
            description: "BigQuery raised the error the expected divergence names, where DuckDB completed",
            recorded: &RELYING,
            answer: Some(effect_answer(
                matched_twice.clone(),
                &["1", "2"],
                &["1", "2"],
            )),
            verified: &RELYING,
            expected_verdict: "diverged",
            expected_unreferenced: 0,
            expects: Some("update_match_raise"),
        },
        ReverseEffectTestCase {
            description: "BigQuery raised another error than the expected divergence names",
            recorded: &RELYING,
            answer: Some(effect_answer(raised, &["1", "2"], &["1", "2"])),
            verified: &RELYING,
            expected_verdict: "failed",
            expected_unreferenced: 0,
            expects: Some("update_match_raise"),
        },
        ReverseEffectTestCase {
            description: "the case expects a divergence, but BigQuery completed",
            recorded: &RELYING,
            answer: Some(effect_answer(
                deleted(1, (10_485_760, 1)),
                &["1", "2"],
                &["2"],
            )),
            verified: &RELYING,
            expected_verdict: "failed",
            expected_unreferenced: 0,
            expects: Some("update_match_raise"),
        },
        ReverseEffectTestCase {
            description: "the case expects a divergence the conversion does not rely on",
            recorded: &DELETE,
            answer: Some(effect_answer(matched_twice, &["1", "2"], &["1", "2"])),
            verified: &DELETE,
            expected_verdict: "failed",
            expected_unreferenced: 0,
            expects: Some("update_match_raise"),
        },
    ];
    for test_case in test_cases {
        let (verdict, unreferenced) = effect_verdict(
            test_case.recorded,
            test_case.answer,
            (test_case.verified, test_case.expects),
        );
        assert_eq!(
            (verdict.as_str(), unreferenced),
            (test_case.expected_verdict, test_case.expected_unreferenced),
            "{}",
            test_case.description
        );
    }
}

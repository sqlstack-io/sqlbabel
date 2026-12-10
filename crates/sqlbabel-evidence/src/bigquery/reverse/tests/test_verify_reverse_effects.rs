//! DuckDB effect cases verified against BigQuery's receipt of their conversion: only equal outcomes and equal table rows pass.

use serde_json::json;

use crate::bigquery::reverse::tests::helpers::{deleted, effect_answer, effect_verdict};
use crate::bigquery::reverse::tests::test_types::{FixedEffect, ReverseEffectTestCase};

const DELETE: FixedEffect = FixedEffect {
    statement: "DELETE FROM t WHERE a = 1",
};
const OTHER: FixedEffect = FixedEffect {
    statement: "DELETE FROM t WHERE a = 1 AND TRUE",
};

#[test]
fn given_a_duckdb_effect_case_and_bigquerys_receipt_of_its_conversion_when_verified_then_only_equal_outcomes_and_rows_pass()
 {
    let raised = json!({
        "state": "FAILED",
        "bytes_billed": 0,
        "error": { "reason": "invalidQuery", "message": "Table t is locked" },
    });
    let test_cases = [
        ReverseEffectTestCase {
            description: "equal count and rows, read in another order",
            recorded: &DELETE,
            answer: Some(effect_answer(deleted(1, 10_485_760), &["2", "1"], &["2"])),
            verified: &DELETE,
            expected_verdict: "passed",
            expected_unreferenced: 0,
        },
        ReverseEffectTestCase {
            description: "the row left differs",
            recorded: &DELETE,
            answer: Some(effect_answer(deleted(1, 10_485_760), &["1", "2"], &["1"])),
            verified: &DELETE,
            expected_verdict: "failed",
            expected_unreferenced: 0,
        },
        ReverseEffectTestCase {
            description: "a row is read twice",
            recorded: &DELETE,
            answer: Some(effect_answer(
                deleted(1, 10_485_760),
                &["1", "2", "2"],
                &["2"],
            )),
            verified: &DELETE,
            expected_verdict: "failed",
            expected_unreferenced: 0,
        },
        ReverseEffectTestCase {
            description: "BigQuery affected another count",
            recorded: &DELETE,
            answer: Some(effect_answer(deleted(2, 10_485_760), &["1", "2"], &["2"])),
            verified: &DELETE,
            expected_verdict: "failed",
            expected_unreferenced: 0,
        },
        ReverseEffectTestCase {
            description: "BigQuery raised where DuckDB completed",
            recorded: &DELETE,
            answer: Some(effect_answer(raised, &["1", "2"], &["1", "2"])),
            verified: &DELETE,
            expected_verdict: "failed",
            expected_unreferenced: 0,
        },
        ReverseEffectTestCase {
            description: "the statement billed past the cap",
            recorded: &DELETE,
            answer: Some(effect_answer(deleted(1, 10_485_761), &["1", "2"], &["2"])),
            verified: &DELETE,
            expected_verdict: "pending",
            expected_unreferenced: 0,
        },
        ReverseEffectTestCase {
            description: "nothing recorded",
            recorded: &DELETE,
            answer: None,
            verified: &DELETE,
            expected_verdict: "pending",
            expected_unreferenced: 0,
        },
        ReverseEffectTestCase {
            description: "the conversion changed since it was recorded",
            recorded: &DELETE,
            answer: Some(effect_answer(deleted(1, 10_485_760), &["1", "2"], &["2"])),
            verified: &OTHER,
            expected_verdict: "pending",
            expected_unreferenced: 2,
        },
    ];
    for test_case in test_cases {
        let (verdict, unreferenced) =
            effect_verdict(test_case.recorded, test_case.answer, test_case.verified);
        assert_eq!(
            (verdict.as_str(), unreferenced),
            (test_case.expected_verdict, test_case.expected_unreferenced),
            "{}",
            test_case.description
        );
    }
}

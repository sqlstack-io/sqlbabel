//! DuckDB cases verified against BigQuery's recording of their conversion: only equal rows, agreeing errors or a relied divergence's own error pass or diverge.

use serde_json::json;

use crate::duckdb::constants::RECORDED_DIALECT;
use crate::duckdb::main::reverse_result_key::reverse_result_key;
use crate::duckdb::tests::helpers::{FixedConversion, reverse_verdict};
use crate::duckdb::tests::test_types::ReverseTestCase;
use crate::verify::models::{ErrorCheck, Verdict};

const ADD: &str = "SELECT x1 + 1 AS r FROM input ORDER BY ordinal";
const OVERFLOW: &str = "SELECT x1 + 9223372036854775807 AS r FROM input ORDER BY ordinal";
const CONVERTED: &str = "SELECT 1 AS r";
const PLAIN: FixedConversion = FixedConversion {
    sql: CONVERTED,
    divergences: &[],
};
const INT64_RAISE: FixedConversion = FixedConversion {
    sql: CONVERTED,
    divergences: &["int64_raise"],
};

fn rows(first: &str) -> serde_json::Value {
    json!({
        "state": "SUCCEEDED",
        "columns": [{ "name": "r", "type": "INT64" }],
        "rows": [[first], [null]],
        "row_count": 2,
    })
}

fn raised(message: &str) -> serde_json::Value {
    json!({ "state": "FAILED", "error": { "reason": "invalidQuery", "message": message } })
}

fn tag(verdict: &Verdict) -> &'static str {
    match verdict {
        Verdict::Passed => "passed",
        Verdict::Failed { .. } => "failed",
        Verdict::Pending => "pending",
        Verdict::Diverged { .. } => "diverged",
        Verdict::Refused { .. } => "refused",
        Verdict::Typed => "typed",
        Verdict::Unproven { .. } => "unproven",
    }
}

#[test]
fn given_a_duckdb_case_and_bigquerys_recording_of_its_conversion_when_verified_then_only_equal_outcomes_pass()
 {
    let test_cases = [
        ReverseTestCase {
            description: "BigQuery's rows equal DuckDB's",
            query: ADD,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(rows("43")),
            expected_verdict: "passed",
            expected_errors_agree: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "one BigQuery value differs",
            query: ADD,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(rows("44")),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "nothing is recorded",
            query: ADD,
            recorded: PLAIN,
            verified: PLAIN,
            answer: None,
            expected_verdict: "pending",
            expected_errors_agree: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "BigQuery raised the error of a divergence the conversion relies on",
            query: ADD,
            recorded: INT64_RAISE,
            verified: INT64_RAISE,
            answer: Some(raised("Integer Overflow")),
            expected_verdict: "diverged",
            expected_errors_agree: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "BigQuery raised where the conversion relies on no divergence",
            query: ADD,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(raised("Integer Overflow")),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "BigQuery raised another divergence's error than the one relied on",
            query: ADD,
            recorded: INT64_RAISE,
            verified: INT64_RAISE,
            answer: Some(raised("Bad bool value: yes")),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "both engines raised an overflow",
            query: OVERFLOW,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(raised("Integer Overflow")),
            expected_verdict: "passed",
            expected_errors_agree: true,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "both engines raised, but different kinds of error",
            query: OVERFLOW,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(raised("Bad bool value: yes")),
            expected_verdict: "passed",
            expected_errors_agree: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "DuckDB raised and BigQuery returned rows",
            query: OVERFLOW,
            recorded: PLAIN,
            verified: PLAIN,
            answer: Some(rows("43")),
            expected_verdict: "failed",
            expected_errors_agree: false,
            expected_unreferenced: 0,
        },
        ReverseTestCase {
            description: "the conversion changed after BigQuery recorded it",
            query: ADD,
            recorded: PLAIN,
            verified: FixedConversion {
                sql: "SELECT 2 AS r",
                divergences: &[],
            },
            answer: Some(rows("43")),
            expected_verdict: "pending",
            expected_errors_agree: false,
            expected_unreferenced: 1,
        },
    ];
    for test_case in test_cases {
        let (verdict, unreferenced, pending) = reverse_verdict(
            test_case.query,
            (&test_case.recorded, test_case.answer.clone()),
            &test_case.verified,
        );
        assert_eq!(
            tag(&verdict.verdict),
            test_case.expected_verdict,
            "{}: {:?}",
            test_case.description,
            verdict.verdict
        );
        assert_eq!(
            matches!(verdict.error_check, Some(ErrorCheck::Agrees { .. })),
            test_case.expected_errors_agree,
            "{}: {:?}",
            test_case.description,
            verdict.error_check
        );
        assert_eq!(
            unreferenced.len(),
            test_case.expected_unreferenced,
            "{}",
            test_case.description
        );
        assert_eq!(
            (pending.source_dialect.as_str(), pending.source_sql.as_str()),
            (RECORDED_DIALECT, test_case.recorded.sql),
            "{}",
            test_case.description
        );
        assert_eq!(
            verdict.hash,
            reverse_result_key(&verdict.reference, test_case.verified.sql),
            "{}",
            test_case.description
        );
    }
}

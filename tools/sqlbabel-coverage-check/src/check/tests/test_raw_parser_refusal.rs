use crate::check::_helpers::receipts::case_result;
use crate::check::models::{LocalVerdict, Reason, SnowflakeSyntax};
use crate::check::tests::helpers::{case_line, receipt_line, with_fields};
use crate::check::tests::test_types::RawParserTestCase;
use crate::formats::models::{Case, Receipt};

/// A clean structural acceptance.
const ACCEPTED: LocalVerdict = LocalVerdict::Accepted {
    opaque: false,
    tree_sha256: None,
};

#[test]
fn given_a_raw_parser_refusal_when_judging_a_case_then_it_counts_as_a_syntax_error_and_nothing_else_does()
 {
    let test_cases = [
        RawParserTestCase {
            description: "a reject case the engine and its raw parser refused, which the parser rejects",
            expect: "reject",
            phase: "raw_parser_refusal",
            local: LocalVerdict::Rejected,
            expected_reason: None,
        },
        RawParserTestCase {
            description: "the same refusal, which the parser accepts",
            expect: "reject",
            phase: "raw_parser_refusal",
            local: ACCEPTED,
            expected_reason: Some(Reason::Disagreement),
        },
        RawParserTestCase {
            description: "an accept case whose receipt the raw parser refused",
            expect: "accept",
            phase: "raw_parser_refusal",
            local: LocalVerdict::Rejected,
            expected_reason: Some(Reason::UnexpectedOutcome),
        },
        RawParserTestCase {
            description: "a reject case on an unsupported feature the raw parser parsed",
            expect: "reject",
            phase: "unsupported_feature",
            local: LocalVerdict::Rejected,
            expected_reason: Some(Reason::UnexpectedOutcome),
        },
        RawParserTestCase {
            description: "an accept case on an unsupported feature, which the parser rejects",
            expect: "accept",
            phase: "unsupported_feature",
            local: LocalVerdict::Rejected,
            expected_reason: Some(Reason::Disagreement),
        },
    ];
    for test_case in test_cases {
        let line: String = with_fields(
            &case_line(
                "check-deferrable",
                "pg.ddl.create-table.o001",
                "SELECT 1",
                &[],
            ),
            serde_json::json!({"expect": test_case.expect}),
        );
        let case: Case = serde_json::from_str(&line).expect("case");
        let receipt: Receipt =
            serde_json::from_str(&receipt_line(&line, test_case.phase)).expect("receipt");
        let result = case_result(&case, &[&receipt], &[&receipt], test_case.local);
        assert_eq!(
            (result.reason, result.snowflake),
            (
                test_case.expected_reason,
                Some(match test_case.phase {
                    "raw_parser_refusal" => SnowflakeSyntax::Refused,
                    _ => SnowflakeSyntax::Parsed,
                })
            ),
            "{}",
            test_case.description
        );
    }
}

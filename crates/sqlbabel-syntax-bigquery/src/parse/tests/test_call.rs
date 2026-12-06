//! Verdicts of the BigQuery GoogleSQL parser for a CALL statement's procedure path and arguments.

use crate::parse::tests::helpers::verdict;
use crate::parse::tests::test_types::{ExpectedVerdict, VerdictTestCase};

#[test]
fn given_a_call_statement_when_parsing_then_the_verdict_is_googlesql() {
    let test_cases = [
        VerdictTestCase {
            description: "a CALL statement names a procedure path and its arguments",
            sql: "CALL BQ.SHOW_GRAPH_EXPAND_SCHEMA(d.g1, 1, v1, output => v2)",
            expected_verdict: ExpectedVerdict::Accepted { opaque: false },
        },
        VerdictTestCase {
            description: "a CALL statement's argument list takes no empty argument",
            sql: "CALL BQ.SHOW_GRAPH_EXPAND_SCHEMA(d.g1, , v1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
        VerdictTestCase {
            description: "a CALL statement's arguments are parenthesised",
            sql: "CALL BQ.REFRESH_MATERIALIZED_VIEW d.t1)",
            expected_verdict: ExpectedVerdict::Rejected { syntax: true },
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            verdict(test_case.sql),
            test_case.expected_verdict,
            "{}",
            test_case.description
        );
    }
}

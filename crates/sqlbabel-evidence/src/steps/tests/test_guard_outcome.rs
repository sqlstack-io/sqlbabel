use std::collections::BTreeMap;

use crate::steps::main::guard_outcome::guard_outcome;
use crate::steps::models::GuardOutcome;
use crate::steps::tests::test_types::GuardOutcomeTestCase;

#[test]
fn given_a_guard_rows_error_when_reading_its_outcome_then_the_guard_whose_message_comes_first_raised()
 {
    let guards = BTreeMap::from([
        ("a guard".to_owned(), "g#?: a".to_owned()),
        ("b guard".to_owned(), "g#?: b".to_owned()),
    ]);
    let test_cases = [
        GuardOutcomeTestCase {
            description: "the error quotes the expression holding the guard that sorts first after the one it raised",
            error: "Code: 395. g#?: b: while executing 'multiIf(x, throwIf(1, 'g#?: a'), throwIf(1, 'g#?: b'))'",
            expected_guard: Some("b guard"),
        },
        GuardOutcomeTestCase {
            description: "the engine error quotes a guard that did not raise",
            error: "Code: 395. DB::Exception: Date32 out of range: while executing 'FUNCTION multiIf(x, throwIf(1, 'g#?: a'), y)'",
            expected_guard: None,
        },
        GuardOutcomeTestCase {
            description: "the error holds one guard's message",
            error: "Runtime error: g#?: a",
            expected_guard: Some("a guard"),
        },
        GuardOutcomeTestCase {
            description: "the error holds no guard's message",
            error: "Conversion error: out of range",
            expected_guard: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            guard_outcome(Err(test_case.error), &guards),
            GuardOutcome::Raised(test_case.expected_guard.map(str::to_owned)),
            "{}",
            test_case.description
        );
    }
}

use std::collections::BTreeSet;

use crate::statements::_helpers::rejections::keep_specific_rejections;
use crate::statements::models::Outcome;
use crate::statements::tests::helpers::statement;
use crate::statements::tests::test_types::RejectionTestCase;

const REJECTION: &str = "translation/functions/f.toml#t009_invalid";

#[test]
fn given_a_matching_rejection_when_its_refusal_is_not_specific_then_it_stays_refused() {
    let test_cases = [
        RejectionTestCase {
            description: "a family refused wholesale under SBL0002, such as ATAN2, stays refused",
            rejection: ("SBL0002", "fn:ATAN2"),
            sibling: (
                "translation/functions/f.toml#t001_valid",
                Outcome::Refused,
                "SBL0002",
                "fn:ATAN2",
            ),
            declared: &[],
            expected_outcome: Outcome::Refused,
            expected_siblings: &[],
        },
        RejectionTestCase {
            description: "an SBL0002 refusal with no valid sibling, as in the HLL-over files, stays refused",
            rejection: ("SBL0002", "fn:HLL_ACCUMULATE"),
            sibling: (
                "translation/functions/f.toml#t002_invalid",
                Outcome::Refused,
                "SBL0002",
                "fn:HLL_ACCUMULATE",
            ),
            declared: &["translation/functions/f.toml#t002_invalid"],
            expected_outcome: Outcome::Refused,
            expected_siblings: &[],
        },
        RejectionTestCase {
            description: "a specific refusal whose valid sibling translates is a matching rejection",
            rejection: ("SBL0003", "node:in"),
            sibling: (
                "translation/functions/f.toml#t001_valid",
                Outcome::Matching,
                "",
                "",
            ),
            declared: &[],
            expected_outcome: Outcome::MatchingRejection,
            expected_siblings: &[],
        },
        RejectionTestCase {
            description: "a valid sibling refused on the same key leaves it refused and is named",
            rejection: ("SBL0003", "fn:AVG"),
            sibling: (
                "translation/functions/f.toml#t001_valid",
                Outcome::Refused,
                "SBL0002",
                "fn:AVG",
            ),
            declared: &[],
            expected_outcome: Outcome::Refused,
            expected_siblings: &["translation/functions/f.toml#t001_valid"],
        },
        RejectionTestCase {
            description: "a valid case refused on the same key in another case file does not count",
            rejection: ("SBL0003", "node:in"),
            sibling: (
                "relational/other.toml#valid",
                Outcome::Refused,
                "SBL0003",
                "node:in",
            ),
            declared: &[],
            expected_outcome: Outcome::MatchingRejection,
            expected_siblings: &[],
        },
        RejectionTestCase {
            description: "a sibling refused on the same key that declares compile_error is not valid input",
            rejection: ("SBL0003", "node:in"),
            sibling: (
                "translation/functions/f.toml#t002_invalid",
                Outcome::Refused,
                "SBL0003",
                "node:in",
            ),
            declared: &["translation/functions/f.toml#t002_invalid"],
            expected_outcome: Outcome::MatchingRejection,
            expected_siblings: &[],
        },
    ];
    for test_case in test_cases {
        let (code, key) = test_case.rejection;
        let (reference, outcome, sibling_code, sibling_key) = test_case.sibling;
        let statements = vec![
            statement(REJECTION, Outcome::MatchingRejection, code, key),
            statement(reference, outcome, sibling_code, sibling_key),
        ];
        let declared: BTreeSet<&str> = test_case
            .declared
            .iter()
            .copied()
            .chain([REJECTION])
            .collect();

        let statements = keep_specific_rejections(statements, &declared);

        assert_eq!(
            statements[0].outcome, test_case.expected_outcome,
            "{}",
            test_case.description
        );
        assert_eq!(
            statements[0].rejection_siblings, test_case.expected_siblings,
            "{}",
            test_case.description
        );
    }
}

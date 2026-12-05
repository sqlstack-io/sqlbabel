//! Link sign-offs: a missing or stale one fails unless `unsigned-signoffs.toml` lists it.

use crate::results::tests::helpers::{
    STALE_SHA256, link_signoff, signoff_problems, unsigned_entry,
};
use crate::results::tests::test_types::{LinkSignoffTestCase, UnsignedListTestCase};

#[test]
fn given_link_signoffs_when_checking_them_then_only_current_or_listed_ones_pass() {
    let both = link_signoff("form-links", "{form}") + &link_signoff("function-links", "{function}");
    let test_cases = [
        LinkSignoffTestCase {
            description: "both links signed off at their current hashes pass",
            review: both.clone(),
            unsigned: String::new(),
            expected_problems: &[],
        },
        LinkSignoffTestCase {
            description: "a stale signed group fails",
            review: link_signoff("form-links", STALE_SHA256)
                + &link_signoff("function-links", "{function}"),
            unsigned: String::new(),
            expected_problems: &["form-links is signed off at another SHA-256"],
        },
        LinkSignoffTestCase {
            description: "an unsigned group not on the list fails",
            review: link_signoff("form-links", "{form}"),
            unsigned: String::new(),
            expected_problems: &["function-links is not signed off"],
        },
        LinkSignoffTestCase {
            description: "an unsigned group on the list passes",
            review: link_signoff("form-links", "{form}"),
            unsigned: unsigned_entry("function-links"),
            expected_problems: &[],
        },
        LinkSignoffTestCase {
            description: "a stale signed group on the list passes",
            review: link_signoff("form-links", STALE_SHA256)
                + &link_signoff("function-links", "{function}"),
            unsigned: unsigned_entry("form-links"),
            expected_problems: &[],
        },
        LinkSignoffTestCase {
            description: "a list entry for a signed, current group fails",
            review: both,
            unsigned: unsigned_entry("form-links"),
            expected_problems: &["form-links is signed off at its current SHA-256"],
        },
    ];
    for test_case in test_cases {
        let problems =
            signoff_problems(&test_case.review, &test_case.unsigned).expect(test_case.description);

        assert_eq!(
            problems.len(),
            test_case.expected_problems.len(),
            "{}: {problems:?}",
            test_case.description
        );
        for (problem, expected) in problems.iter().zip(test_case.expected_problems) {
            assert!(
                problem.contains(expected),
                "{}: {problem}",
                test_case.description
            );
        }
    }
}

#[test]
fn given_a_wrong_unsigned_list_when_loading_it_then_it_fails() {
    let test_cases = [
        UnsignedListTestCase {
            description: "an entry naming no link subject",
            unsigned: unsigned_entry("not-translatable:hosted"),
            expected_problem: "is not a link subject",
        },
        UnsignedListTestCase {
            description: "an entry listed twice",
            unsigned: unsigned_entry("form-links") + &unsigned_entry("form-links"),
            expected_problem: "is listed twice",
        },
        UnsignedListTestCase {
            description: "an entry without the work that removes it",
            unsigned:
                "[[unsigned]]\nsubject = \"form-links\"\nreason = \"r\"\nremoved_by = \" \"\n"
                    .to_owned(),
            expected_problem: "needs a reason and the work that removes it",
        },
    ];
    for test_case in test_cases {
        let problems = signoff_problems("", &test_case.unsigned).expect_err(test_case.description);

        assert!(
            problems
                .iter()
                .any(|problem| problem.contains(test_case.expected_problem)),
            "{}: {problems:?}",
            test_case.description
        );
    }
}

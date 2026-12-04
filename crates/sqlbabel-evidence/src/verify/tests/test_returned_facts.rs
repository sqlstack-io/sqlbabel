//! The facts a Databricks DESCRIBE returns compare with a replay's once listed facts are written alike, and only those.

use crate::verify::tests::helpers::replayed_facts;
use crate::verify::tests::test_types::ReturnedFactsTestCase;

#[test]
fn given_returned_facts_when_normalised_then_only_an_owner_location_or_time_may_differ() {
    let recorded = replayed_facts(("c", "alice", "/a", "2026-12-03 15:27"), true);
    assert_eq!(
        recorded,
        [
            "<home_catalog>",
            "<case_schema>",
            "c",
            "<owner>",
            "<location>",
            "<time>"
        ],
        "the receipt's own writing of each fact"
    );
    let test_cases = [
        ReturnedFactsTestCase {
            description: "another owner, location and time compare equal",
            comment: "c",
            owner: "bob",
            location: "/b",
            created: "2026-12-04 02:00",
            facts: true,
            expected_equal: true,
        },
        ReturnedFactsTestCase {
            description: "another comment still differs",
            comment: "d",
            owner: "alice",
            location: "/a",
            created: "2026-12-03 15:27",
            facts: true,
            expected_equal: false,
        },
        ReturnedFactsTestCase {
            description: "a receipt naming no facts compares an owner as returned",
            comment: "c",
            owner: "bob",
            location: "/a",
            created: "2026-12-03 15:27",
            facts: false,
            expected_equal: false,
        },
    ];
    for test_case in test_cases {
        let replayed = replayed_facts(
            (
                test_case.comment,
                test_case.owner,
                test_case.location,
                test_case.created,
            ),
            test_case.facts,
        );
        assert_eq!(
            replayed == recorded,
            test_case.expected_equal,
            "{}",
            test_case.description
        );
    }
}

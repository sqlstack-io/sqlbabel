use crate::cases::tests::helpers::{hashes, hashes_in};
use crate::cases::tests::test_types::{GoldenHashTestCase, HashTestCase};

/// The second case of the test file, its query and order, which the effect variants replace.
const SORTED_QUERY: &str =
    "query = \"SELECT a FROM input ORDER BY a\"\norder = \"ordered\"\ntags = []";

#[test]
fn given_case_edit_when_hashing_then_only_result_changing_edits_change_the_hash() {
    let baseline = hashes("", "");
    let test_cases = [
        HashTestCase {
            description: "an unchanged file hashes the same",
            replace: "",
            with: "",
            expected_same_hash: true,
        },
        HashTestCase {
            description: "a new description keeps the hash",
            replace: "CONCAT with NULL and empty inputs.",
            with: "Another description.",
            expected_same_hash: true,
        },
        HashTestCase {
            description: "a new expression changes the hash",
            replace: "expression = \"CONCAT(a, b)\"",
            with: "expression = \"CONCAT(b, a)\"",
            expected_same_hash: false,
        },
        HashTestCase {
            description: "a changed input value changes the hash",
            replace: "[\"'gift'\", \"NULL\"]",
            with: "[\"'gift'\", \"'tag'\"]",
            expected_same_hash: false,
        },
        HashTestCase {
            description: "marking a case as typing evidence keeps the hash",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nevidence = \"typing\"\nvalues = true",
            expected_same_hash: true,
        },
        HashTestCase {
            description: "recording no values changes the hash",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nevidence = \"typing\"\nvalues = false",
            expected_same_hash: false,
        },
        HashTestCase {
            description: "a project function the case defines changes the hash",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\n\n[[case.function]]\nname = \"wrapped\"\narguments = [{ name = \"t\", type = \"VARCHAR\" }]\nreturns = \"VARCHAR\"\nbody = \"t\"",
            expected_same_hash: false,
        },
        HashTestCase {
            description: "an empty setup keeps the hash",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nsetup = []",
            expected_same_hash: true,
        },
        HashTestCase {
            description: "a setup statement changes the hash",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nsetup = [\"SET x = 1\"]",
            expected_same_hash: false,
        },
        HashTestCase {
            description: "another session profile changes the hash",
            replace: "session_profile = \"utc-v1\"",
            with: "session_profile = \"utc-v2\"",
            expected_same_hash: false,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            hashes(test_case.replace, test_case.with)[0] == baseline[0],
            test_case.expected_same_hash,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_effect_case_edit_when_hashing_then_its_statements_and_probes_change_the_hash() {
    let effect = "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]";
    let baseline = hashes_in("postgres", (SORTED_QUERY, effect));
    let test_cases = [
        HashTestCase {
            description: "the same effect hashes the same",
            replace: SORTED_QUERY,
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_same_hash: true,
        },
        HashTestCase {
            description: "another statement changes the hash",
            replace: SORTED_QUERY,
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (2)\"]\nstate = [{ table = \"t\" }]",
            expected_same_hash: false,
        },
        HashTestCase {
            description: "another probe changes the hash",
            replace: SORTED_QUERY,
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ catalogue = \"columns\", table = \"t\" }]",
            expected_same_hash: false,
        },
        HashTestCase {
            description: "declaring the state unchanged changes the hash",
            replace: SORTED_QUERY,
            with: "tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nunchanged = true\nstate = [{ table = \"t\" }]",
            expected_same_hash: false,
        },
        HashTestCase {
            description: "a setup statement changes the hash",
            replace: SORTED_QUERY,
            with: "tags = [\"effect\"]\nsetup = [\"CREATE TABLE t (a integer)\"]\n\n[case.effect]\nstatements = [\"INSERT INTO t VALUES (1)\"]\nstate = [{ table = \"t\" }]",
            expected_same_hash: false,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            hashes_in("postgres", (test_case.replace, test_case.with))[1] == baseline[1],
            test_case.expected_same_hash,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_cases_without_an_effect_when_hashing_then_their_hashes_are_the_ones_recorded_before_effects()
 {
    // Computed by the loader before effect cases existed.
    let test_cases = [
        GoldenHashTestCase {
            description: "the expression case",
            index: 0,
            expected_hash: "539d31d43a0495fea524d075b0d8802c4c6e4f474c06c4aeb8825bc9ec78fde7",
        },
        GoldenHashTestCase {
            description: "the query case",
            index: 1,
            expected_hash: "b3a8dcce89cf4605084931c6837524409a9a270de8ad8c57772d550581637d86",
        },
    ];
    let observed = hashes("", "");
    for test_case in test_cases {
        assert_eq!(
            observed[test_case.index], test_case.expected_hash,
            "{}",
            test_case.description
        );
    }
}

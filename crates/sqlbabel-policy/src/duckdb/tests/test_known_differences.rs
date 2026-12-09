use crate::duckdb::constants::KNOWN_DIFFERENCES;
use crate::duckdb::main::duckdb_policy::duckdb_policy;
use crate::duckdb::main::known_difference::known_difference;
use crate::duckdb::tests::test_types::{DetailCountTestCase, EntryCheckTestCase, LookupTestCase};
use crate::known_differences::tests::helpers::{
    entries_off_style_of, entries_unlike, internal_names_in_text_of, notes_off_style_of,
};

#[test]
fn given_a_name_when_looking_up_a_duckdb_known_difference_then_only_its_divergences_find_one() {
    let test_cases = [
        LookupTestCase {
            description: "a DuckDB divergence name finds its entry",
            name: "case_mapping",
            expected_title: Some("Plain LOWER and UPPER map a few rare characters differently"),
        },
        LookupTestCase {
            description: "a Snowflake divergence is not one of DuckDB's",
            name: "hash",
            expected_title: None,
        },
    ];
    for test_case in test_cases {
        let title = known_difference(test_case.name).map(|entry| entry.title);
        assert_eq!(title, test_case.expected_title, "{}", test_case.description);
    }
}

#[test]
fn given_the_duckdb_policy_when_checking_its_known_differences_then_each_matches_in_plain_words() {
    let test_cases = [
        EntryCheckTestCase {
            description: "every divergence has exactly one entry, failing as the policy says",
            findings: || entries_unlike(KNOWN_DIFFERENCES, duckdb_policy()),
            expected_findings: &[],
        },
        EntryCheckTestCase {
            description: "no text names a construct key, session name or internal word",
            findings: || internal_names_in_text_of(KNOWN_DIFFERENCES, duckdb_policy()),
            expected_findings: &[],
        },
        EntryCheckTestCase {
            description: "texts are short and each failure ends its wrong_when the same way, saying where the converted SQL raises, since BigQuery runs it",
            findings: || {
                entries_off_style_of(KNOWN_DIFFERENCES)
                    .into_iter()
                    .filter(|finding| {
                        !finding.ends_with("does not say where DuckDB raises an error")
                    })
                    .collect()
            },
            expected_findings: &[],
        },
        EntryCheckTestCase {
            description: "a diagnostic shows every entry's notes as whole, labelled sentences",
            findings: || notes_off_style_of(KNOWN_DIFFERENCES),
            expected_findings: &[],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            (test_case.findings)(),
            test_case.expected_findings,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_case_mapping_when_listing_its_characters_then_it_names_57_lower_and_157_upper() {
    let test_cases = [DetailCountTestCase {
        description: "the lower list names U+03A3 once more, as its word-final note",
        count: || {
            let details = known_difference("case_mapping")
                .and_then(|entry| entry.details)
                .unwrap_or_default();
            let (lower, upper) = details.split_once("Upper case").unwrap_or_default();
            (lower.matches("U+").count(), upper.matches("U+").count())
        },
        expected_count: (57 + 1, 157),
    }];
    for test_case in test_cases {
        assert_eq!(
            (test_case.count)(),
            test_case.expected_count,
            "{}",
            test_case.description
        );
    }
}

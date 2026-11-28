use crate::databricks::constants::KNOWN_DIFFERENCES;
use crate::databricks::main::databricks_policy::databricks_policy;
use crate::databricks::main::known_difference::known_difference;
use crate::databricks::tests::test_types::{EntryCheckTestCase, LookupTestCase};
use crate::known_differences::tests::helpers::{
    entries_off_style_of, entries_unlike, internal_names_in_text_of, notes_off_style_of,
};

#[test]
fn given_a_name_when_looking_up_a_databricks_known_difference_then_only_its_divergences_find_one() {
    let test_cases = [
        LookupTestCase {
            description: "a Databricks divergence name finds its entry",
            name: "sin_last_place",
            expected_title: Some("SIN can differ from Databricks in the last bit"),
        },
        LookupTestCase {
            description: "a Snowflake divergence is not one of Databricks's",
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
fn given_the_databricks_policy_when_checking_its_known_differences_then_each_matches_in_plain_words()
 {
    let test_cases = [
        EntryCheckTestCase {
            description: "every divergence has exactly one entry, failing as the policy says",
            findings: || entries_unlike(KNOWN_DIFFERENCES, databricks_policy()),
            expected_findings: &[],
        },
        EntryCheckTestCase {
            description: "no text names a construct key, session name or internal word",
            findings: || internal_names_in_text_of(KNOWN_DIFFERENCES, databricks_policy()),
            expected_findings: &[],
        },
        EntryCheckTestCase {
            description: "texts are short and each failure ends its wrong_when the same way",
            findings: || entries_off_style_of(KNOWN_DIFFERENCES),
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

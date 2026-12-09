use crate::duckdb::constants::KNOWN_DIFFERENCES;
use crate::duckdb::main::duckdb_policy::duckdb_policy;
use crate::duckdb::main::known_difference::known_difference;
use crate::known_differences::tests::helpers::{
    entries_off_style_of, entries_unlike, internal_names_in_text_of, notes_off_style_of,
};

#[test]
fn given_a_name_when_looking_up_a_duckdb_known_difference_then_only_its_divergences_find_one() {
    assert_eq!(
        known_difference("case_mapping").map(|entry| entry.title),
        Some("Plain LOWER and UPPER map a few rare characters differently")
    );
    assert_eq!(known_difference("hash").map(|entry| entry.title), None);
}

#[test]
fn given_the_duckdb_policy_when_checking_its_known_differences_then_each_matches_in_plain_words() {
    // BigQuery runs the converted SQL, so a loud entry says where the converted SQL raises, not DuckDB.
    let style: Vec<String> = entries_off_style_of(KNOWN_DIFFERENCES)
        .into_iter()
        .filter(|finding| !finding.ends_with("does not say where DuckDB raises an error"))
        .collect();
    assert_eq!(
        entries_unlike(KNOWN_DIFFERENCES, duckdb_policy()),
        Vec::<String>::new()
    );
    assert_eq!(
        internal_names_in_text_of(KNOWN_DIFFERENCES, duckdb_policy()),
        Vec::<String>::new()
    );
    assert_eq!(style, Vec::<String>::new());
    assert_eq!(notes_off_style_of(KNOWN_DIFFERENCES), Vec::<String>::new());
}

#[test]
fn given_case_mapping_when_listing_its_characters_then_it_names_57_lower_and_157_upper() {
    let details = known_difference("case_mapping")
        .and_then(|entry| entry.details)
        .unwrap_or_default();
    let (lower, upper) = details.split_once("Upper case").unwrap_or_default();
    assert_eq!(
        (lower.matches("U+").count(), upper.matches("U+").count()),
        (57 + 1, 157),
        "the lower list names U+03A3 once more, as its word-final note"
    );
}

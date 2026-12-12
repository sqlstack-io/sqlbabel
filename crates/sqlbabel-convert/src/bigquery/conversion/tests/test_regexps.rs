//! Reading RE2 patterns: whether every match holds a character, and how many capturing groups there are.

use crate::bigquery::conversion::_helpers::functions::regexps::{capture_groups, never_empty};
use crate::bigquery::conversion::tests::test_types::{CaptureGroupsTestCase, NeverEmptyTestCase};

/// A pattern reads as never empty only where one of its items, or one in every branch, must consume a character.
#[test]
fn given_a_pattern_when_reading_whether_it_matches_empty_then_only_a_required_character_makes_it_never_empty()
 {
    let test_cases = [
        NeverEmptyTestCase {
            description: "a class repeated at least once consumes a character",
            pattern: "[a-z]+",
            expected_never_empty: true,
        },
        NeverEmptyTestCase {
            description: "literal characters after a group consume characters",
            pattern: "(B)ig",
            expected_never_empty: true,
        },
        NeverEmptyTestCase {
            description: "anchors and a starred item consume nothing",
            pattern: "^a*$",
            expected_never_empty: false,
        },
        NeverEmptyTestCase {
            description: "a starred item may match empty",
            pattern: "x*",
            expected_never_empty: false,
        },
        NeverEmptyTestCase {
            description: "every branch of the alternation consumes a character",
            pattern: "a|b",
            expected_never_empty: true,
        },
        NeverEmptyTestCase {
            description: "an empty branch matches empty",
            pattern: "a|",
            expected_never_empty: false,
        },
        NeverEmptyTestCase {
            description: "the character after an optional group consumes one",
            pattern: "(?:ab)?c",
            expected_never_empty: true,
        },
        NeverEmptyTestCase {
            description: "an optional group may match empty",
            pattern: "(a)?",
            expected_never_empty: false,
        },
        NeverEmptyTestCase {
            description: "a repetition from zero may match empty",
            pattern: "a{0,2}",
            expected_never_empty: false,
        },
        NeverEmptyTestCase {
            description: "a repetition from two consumes characters",
            pattern: "a{2}",
            expected_never_empty: true,
        },
        NeverEmptyTestCase {
            description: "a word boundary consumes nothing but the letters after it do",
            pattern: r"\bfoo",
            expected_never_empty: true,
        },
        NeverEmptyTestCase {
            description: "a word boundary alone consumes nothing",
            pattern: r"\b",
            expected_never_empty: false,
        },
        NeverEmptyTestCase {
            description: "the empty pattern matches empty",
            pattern: "",
            expected_never_empty: false,
        },
        NeverEmptyTestCase {
            description: "a flag group is a syntax this reading is unsure of",
            pattern: "(?i)a",
            expected_never_empty: false,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            never_empty(test_case.pattern),
            test_case.expected_never_empty,
            "{}: {}",
            test_case.description,
            test_case.pattern
        );
    }
}

/// RE2's capturing groups, not the parentheses an escape, a class, a quote or a non-capturing group holds.
#[test]
fn given_a_pattern_when_counting_its_groups_then_only_capturing_groups_count() {
    let test_cases = [
        CaptureGroupsTestCase {
            description: "a pattern without parentheses has no group",
            pattern: "ab",
            expected_groups: Some(0),
        },
        CaptureGroupsTestCase {
            description: "one plain group captures",
            pattern: "(a)b",
            expected_groups: Some(1),
        },
        CaptureGroupsTestCase {
            description: "two plain groups capture",
            pattern: "(a)(b)",
            expected_groups: Some(2),
        },
        CaptureGroupsTestCase {
            description: "named groups capture and a non-capturing group does not",
            pattern: "(?:a)(?P<n>b)(?<m>c)",
            expected_groups: Some(2),
        },
        CaptureGroupsTestCase {
            description: "a flag group does not capture",
            pattern: "(?i)a",
            expected_groups: Some(0),
        },
        CaptureGroupsTestCase {
            description: "parentheses in a class, after an escape or in a quote do not capture",
            pattern: r"[(]\(\Q(\E",
            expected_groups: Some(0),
        },
        CaptureGroupsTestCase {
            description: "a leading ] and a named class stay inside their class",
            pattern: r"[]()][[:alpha:](]\Q(",
            expected_groups: Some(0),
        },
        CaptureGroupsTestCase {
            description: "a negated class's leading ] stays inside it",
            pattern: "[^](]+(x)",
            expected_groups: Some(1),
        },
        CaptureGroupsTestCase {
            description: "a class that does not close is unread",
            pattern: "[a",
            expected_groups: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            capture_groups(test_case.pattern),
            test_case.expected_groups,
            "{}: {}",
            test_case.description,
            test_case.pattern
        );
    }
}

use crate::helpers::{jaro_error, jaro_mismatches, jaro_reference};
use crate::test_types::{JaroDifferentialTestCase, JaroRaiseTestCase};

#[test]
fn given_generated_text_pairs_when_converting_jaro_winkler_similarity_then_duckdb_scores_each_as_the_reference()
 {
    let test_cases = [JaroDifferentialTestCase {
        description: "40,000 pairs of ASCII letters, a two-byte character and two characters above U+FFFF",
        seed: 0x9E37_79B9_7F4A_7C15,
        pairs: 40_000,
        expected_mismatches: 0,
    }];
    for test_case in test_cases {
        assert_eq!(
            jaro_mismatches(test_case.seed, test_case.pairs),
            test_case.expected_mismatches,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_jaro_score_below_two_thirds_with_a_common_prefix_when_running_then_duckdb_raises() {
    let test_cases = [JaroRaiseTestCase {
        description: "a Jaro score of 0.6 with one common leading unit, where no recording shows the boost",
        left: "abcde",
        right: "aexyzw",
        expected_mention: "below 2/3",
    }];
    for test_case in test_cases {
        assert_eq!(
            jaro_reference(test_case.left, test_case.right),
            None,
            "{}",
            test_case.description
        );
        let error = jaro_error(test_case.left, test_case.right);
        assert!(
            error.contains(test_case.expected_mention),
            "{}: {error}",
            test_case.description
        );
    }
}

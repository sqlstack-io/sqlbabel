//! The pattern readers against PostgreSQL 17's own answers.

use crate::patterns::tests::helpers::compared_with_postgres;
use crate::patterns::tests::test_types::RecordedOperatorTestCase;

/// The patterns PostgreSQL reads that the reader refuses: each for a construct it does not read, such as a backreference or an escape of digits in a bracket expression, and `a,1234`, whose number past RE2's repetition limit `re2_subset` reads as a count.
const UNSUPPORTED: &[&str] = &[
    "(?!a)",
    "(?#c)a",
    "(?=a)",
    "(?i)a",
    "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)\\10",
    "(a)\\1",
    "(a)\\4294967297",
    "***:a",
    "***=a.",
    "[[.a.]]",
    "[[:<:]]b",
    "[[:>:]]",
    "[[=a=]]",
    "[\\101]",
    "[\\12]",
    "[\\D]",
    "\\cA",
    "\\m",
    "\\u0041",
    "\\x41",
    "\\y",
    "a,1234",
];

#[test]
fn given_postgres_17_answers_when_each_pattern_is_read_then_it_matches_the_same_texts_or_is_refused_alike()
 {
    let test_cases = [
        RecordedOperatorTestCase {
            description: "~ matches exactly the texts PostgreSQL matches, and refuses what it refuses",
            operator: "~",
            expected_unsupported: UNSUPPORTED,
        },
        RecordedOperatorTestCase {
            description: "~* folds ASCII letters only, as PostgreSQL's C locale does",
            operator: "~*",
            expected_unsupported: UNSUPPORTED,
        },
        RecordedOperatorTestCase {
            description: "SIMILAR TO reads every recorded pattern through PostgreSQL's similar_escape",
            operator: "SIMILAR TO",
            expected_unsupported: &[],
        },
    ];
    for test_case in test_cases {
        let (differences, unsupported) = compared_with_postgres(test_case.operator);
        assert_eq!(
            differences,
            Vec::<String>::new(),
            "{}",
            test_case.description
        );
        assert_eq!(
            unsupported, test_case.expected_unsupported,
            "{}",
            test_case.description
        );
    }
}

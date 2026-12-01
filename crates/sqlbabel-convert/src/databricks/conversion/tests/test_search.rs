//! Databricks SEARCH and ISEARCH in substring mode, converted to DuckDB, and the ones refused.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::models::DatabricksType;
use crate::databricks::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_search_in_substring_mode_when_converted_then_duckdb_tests_each_string_argument() {
    let test_cases = [
        ConvertTestCase {
            description: "SEARCH tests each STRING argument with an OR, skipping an INT and keeping a NULL",
            query: "SELECT search(x1, s, NULL, 'a.b', mode => 'SUBSTRING') AS r FROM input",
            expected_sql: &["(contains(\"s\", 'a.b') OR contains(NULL, 'a.b')) AS \"r\""],
            expected_types: &[DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "SEARCH of only arguments it skips is FALSE, and of a NULL pattern NULL",
            query: "SELECT search(x1, 'a') AS r, search(s, NULL) AS n FROM input",
            expected_sql: &["FALSE AS \"r\"", "CAST(NULL AS BOOLEAN) AS \"n\""],
            expected_types: &[DatabricksType::Boolean, DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "ISEARCH lowers both sides as UTF8_LCASE does, capital I with dot above and final sigma first",
            query: "SELECT isearch(s, 'Ab') AS r FROM input",
            expected_sql: &[
                "contains((CASE WHEN regexp_matches(replace(replace(\"s\", '\u{130}', 'i\u{307}'), '\u{3c2}', '\u{3c3}'), ",
                "ELSE lower(replace(replace(\"s\", '\u{130}', 'i\u{307}'), '\u{3c2}', '\u{3c3}')) END), lower(replace(replace('Ab', ",
            ],
            expected_types: &[DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "ISEARCH raises for a target holding capital I with dot above where the pattern could match half its lower case",
            query: "SELECT isearch(s, 'xI') AS r, isearch(s, '\u{307}x') AS d, isearch(s, 'İ') AS w FROM input",
            expected_sql: &[
                "(CASE WHEN contains(\"s\", '\u{130}') THEN CAST(error('no recording shows ISEARCH matching part of a capital I with dot above') AS BOOLEAN) ELSE contains(",
                "END)) AS \"d\", (contains((CASE",
            ],
            expected_types: &[
                DatabricksType::Boolean,
                DatabricksType::Boolean,
                DatabricksType::Boolean,
            ],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<DatabricksType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_search_outside_substring_mode_or_a_constant_pattern_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "word mode, which splits at UAX #29 word boundaries",
            query: "SELECT search(s, 'a', mode => 'word') AS r FROM input",
            expected_reason: "in a mode other than substring",
        },
        RefuseTestCase {
            description: "a pattern read from a column",
            query: "SELECT search(s, s) AS r FROM input",
            expected_reason: "of a pattern other than a non-empty constant string",
        },
        RefuseTestCase {
            description: "an empty pattern, which no recording shows",
            query: "SELECT isearch(s, '') AS r FROM input",
            expected_reason: "of a pattern other than a non-empty constant string",
        },
        RefuseTestCase {
            description: "an array, whose strings Databricks searches",
            query: "SELECT search(array(s), 'a') AS r FROM input",
            expected_reason: "of an array, map, struct or VARIANT",
        },
        RefuseTestCase {
            description: "a pattern alone",
            query: "SELECT search('a') AS r FROM input",
            expected_reason: "without a pattern and an expression to search",
        },
    ];
    for test_case in test_cases {
        let reason = analyze(&format!("{FIXTURE}{}", test_case.query))
            .expect_err(test_case.description)
            .reason;
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}

use crate::helpers::{converted_first_value, converted_run_error};
use crate::test_types::{ChainValueTestCase, RunErrorTestCase};

#[test]
fn given_snowflake_math_boundaries_when_running_then_values_match_the_recordings() {
    let test_cases = [
        ChainValueTestCase {
            description: "ATAN2 gives positive pi on the negative axis even for negative zero",
            sql: "SELECT (ATAN2('-0'::FLOAT, -1) = PI())::VARCHAR AS r",
            expected_value: "true",
        },
        ChainValueTestCase {
            description: "LOG reads the original column b as its argument, not the bound base",
            sql: "SELECT LOG(2, b)::VARCHAR AS r FROM (SELECT 8 AS b)",
            expected_value: "3",
        },
        ChainValueTestCase {
            description: "ROUND reads the original column v as its scale before binding the digits",
            sql: "SELECT ROUND(1450, v)::VARCHAR AS r FROM (SELECT -2 AS v)",
            expected_value: "1500",
        },
        ChainValueTestCase {
            description: "ATANH accepts its negative endpoint",
            sql: "SELECT ATANH(-1)::VARCHAR AS r",
            expected_value: "-inf",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_math_inputs_outside_the_domain_when_running_then_the_recorded_error_is_raised() {
    let test_cases = [
        RunErrorTestCase {
            description: "LOG rejects a base of one",
            sql: "SELECT LOG(1, 8) AS r",
            expected_mention: "100043",
        },
        RunErrorTestCase {
            description: "ACOSH needs an argument at least one",
            sql: "SELECT ACOSH(0.5) AS r",
            expected_mention: "100044",
        },
    ];
    for test_case in test_cases {
        assert!(
            converted_run_error(test_case.sql)
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}",
            test_case.description
        );
    }
}

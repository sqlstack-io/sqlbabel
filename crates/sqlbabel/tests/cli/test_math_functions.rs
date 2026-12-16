use crate::helpers::{convert_streams, converted_first_value, converted_run_error};
use crate::test_types::{ChainValueTestCase, RunErrorTestCase, ValueTestCase};

#[test]
fn given_snowflake_math_boundaries_when_running_then_values_match_the_recordings() {
    let test_cases = [
        ChainValueTestCase {
            description: "right padding extends the shorter first operand by a whole zero byte",
            sql: "SELECT (BITXOR(TO_BINARY('0F'), TO_BINARY('FF01'), 'RIGHT') = TO_BINARY('F001'))::VARCHAR AS r",
            expected_value: "true",
        },
        ChainValueTestCase {
            description: "a repeated integer contributes once to distinct XOR",
            sql: "SELECT BITXOR_AGG(DISTINCT v)::VARCHAR AS r FROM VALUES (3),(3),(5) AS t(v)",
            expected_value: "6",
        },
        ChainValueTestCase {
            description: "L1 distance widens before subtracting opposite signed INT endpoints",
            sql: "SELECT VECTOR_L1_DISTANCE(PARSE_JSON('[-2147483648,2]')::ARRAY::VECTOR(INT,2), PARSE_JSON('[2147483647,-3]')::ARRAY::VECTOR(INT,2))::VARCHAR AS r",
            expected_value: "4294967300",
        },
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
            description: "CEIL carries into the 38th whole digit before scaling",
            sql: "SELECT CEIL(1::NUMBER(38,1), -37)::VARCHAR AS r",
            expected_value: "10000000000000000000000000000000000000",
        },
        ChainValueTestCase {
            description: "FLOOR carries negative fractions into the 38th whole digit",
            sql: "SELECT FLOOR(-0.1::NUMBER(38,1), -37)::VARCHAR AS r",
            expected_value: "-10000000000000000000000000000000000000",
        },
        ChainValueTestCase {
            description: "a scale column keeps the full width in both directions",
            sql: "SELECT (CEIL(1, s) = 100 AND FLOOR(-1, s) = -100)::VARCHAR AS r FROM (SELECT -2 AS s)",
            expected_value: "true",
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
fn given_a_literal_scale_beyond_the_known_precision_when_converting_then_it_refuses() {
    let test_cases = [
        ValueTestCase {
            description: "a positive hundred cannot fit the inferred two digits",
            sql: "SELECT CEIL(1, -2) AS r",
            expected_value: "wider result precision",
        },
        ValueTestCase {
            description: "a negative hundred cannot fit the inferred two digits",
            sql: "SELECT FLOOR(-1, -2) AS r",
            expected_value: "wider result precision",
        },
    ];
    for test_case in test_cases {
        let (stdout, stderr) = convert_streams(test_case.sql, &["--no-config"]);
        assert!(
            stdout.is_empty() && stderr.contains(test_case.expected_value),
            "{}: {stdout}{stderr}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_math_inputs_outside_the_domain_when_running_then_the_recorded_error_is_raised() {
    let test_cases = [
        RunErrorTestCase {
            description: "the FLOAT recording does not settle ties",
            sql: "SELECT BITAND_AGG(v::FLOAT) AS r FROM VALUES (2.5),(3) AS t(v)",
            expected_mention: "away from a rounding tie",
        },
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

use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::main::number_ties::number_ties;
use crate::steps::tests::test_types::NumberTiesTestCase;

#[test]
fn given_number_operand_types_when_choosing_tie_rows_then_the_exact_result_is_half_the_last_result_digit()
 {
    let test_cases = [
        NumberTiesTestCase {
            description: "a product kept at its full scale never rounds, so it has no tie",
            step: "snowflake.multiply",
            types: [(1, 1), (1, 1)],
            result_scale: 2,
            expected_first: None,
        },
        NumberTiesTestCase {
            // 0.0000000005 × 0.0010000000 = 5·10^-13, half of 10^-12.
            description: "a product past scale 12 ties on five of the least unit times a power of ten",
            step: "snowflake.multiply",
            types: [(20, 10), (20, 10)],
            result_scale: 12,
            expected_first: Some(["0.0000000005", "0.0010000000"]),
        },
        NumberTiesTestCase {
            // 0.01 / 2000000 = 5·10^-9, half of 10^-8; a divisor of five digits cannot reach it.
            description: "a quotient ties on a power of ten over two million where the divisor holds it",
            step: "snowflake.divide",
            types: [(10, 2), (10, 0)],
            result_scale: 8,
            expected_first: Some(["0.01", "2000000"]),
        },
        NumberTiesTestCase {
            description: "a divisor too narrow for the tie gives none",
            step: "snowflake.divide",
            types: [(10, 2), (5, 0)],
            result_scale: 8,
            expected_first: None,
        },
        NumberTiesTestCase {
            description: "a sum has no rounding to tie",
            step: "snowflake.add",
            types: [(20, 10), (20, 10)],
            result_scale: 10,
            expected_first: None,
        },
    ];
    for test_case in test_cases {
        let types: Vec<SnowflakeType> = test_case
            .types
            .iter()
            .map(|&(precision, scale)| SnowflakeType::Number { precision, scale })
            .collect();
        let rows = number_ties(test_case.step, &types, test_case.result_scale);
        let first: Option<Vec<Option<String>>> = rows.first().cloned();
        let expected = test_case
            .expected_first
            .map(|row| row.iter().map(|value| Some((*value).to_owned())).collect());
        assert_eq!(first, expected, "{}", test_case.description);
        if expected.is_some() {
            assert_eq!(rows.len(), 4, "{}: every sign", test_case.description);
        }
    }
}

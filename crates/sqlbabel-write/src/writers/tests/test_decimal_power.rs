use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::DROPPED_POWER_DIGITS;
use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::decimal_square;
use crate::writers::tests::test_types::DifferenceTestCase;

#[test]
fn given_a_power_from_postgresql_when_writing_then_only_one_that_loses_digits_is_named() {
    let test_cases = [
        DifferenceTestCase {
            description: "PostgreSQL has its own digits",
            node: decimal_square(10, 2),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "strict refuses a power of more than 16 digits",
            node: decimal_square(9, 2),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "whole power of a decimal",
                difference: DROPPED_POWER_DIGITS.name,
            }),
        },
        DifferenceTestCase {
            description: "a power of more than 16 digits is named",
            node: decimal_square(9, 2),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![DROPPED_POWER_DIGITS]),
        },
        DifferenceTestCase {
            description: "one of 16 digits loses nothing",
            node: decimal_square(8, 2),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a long power of a whole number loses nothing",
            node: decimal_square(19, 0),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, test_case.allowed)
                .map(|written| written.differences),
            test_case.expected_differences,
            "{}",
            test_case.description
        );
    }
}

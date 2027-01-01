use sqlbabel_tree::operations::models::{DecimalType, Operation, PastType, RootDigits};
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::ROOT_DIGITS;
use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::decimal_root;
use crate::writers::tests::test_types::DifferenceTestCase;

#[test]
fn given_the_root_of_a_decimal_when_writing_then_only_the_same_digits_need_no_name() {
    let named = || Ok(vec![ROOT_DIGITS]);
    let strict = || {
        Err(Refusal::OnlyWithDifference {
            operation: "square root of a decimal",
            difference: ROOT_DIGITS.name,
        })
    };
    let test_cases = [
        DifferenceTestCase {
            description: "PostgreSQL has BigQuery's digits for a short number",
            node: decimal_root(RootDigits::Nine),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "strict refuses a last digit that can be 1 off",
            node: decimal_root(RootDigits::NineInBinary),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: strict(),
        },
        DifferenceTestCase {
            description: "a last digit that can be 1 off is named",
            node: decimal_root(RootDigits::NineInBinary),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: named(),
        },
        DifferenceTestCase {
            description: "floating point is named for a short number too",
            node: decimal_root(RootDigits::Nine),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: named(),
        },
        DifferenceTestCase {
            description: "BigQuery does not have PostgreSQL's digits",
            node: decimal_root(RootDigits::ByValue),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: strict(),
        },
        DifferenceTestCase {
            description: "a calculation around it could make the gap larger",
            node: Node::Operation {
                operation: Operation::Negate {
                    value: DecimalType {
                        precision: 38,
                        scale: 9,
                    },
                    past: PastType::Error,
                },
                operands: vec![decimal_root(RootDigits::Nine)],
            },
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "square root of a decimal",
            }),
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

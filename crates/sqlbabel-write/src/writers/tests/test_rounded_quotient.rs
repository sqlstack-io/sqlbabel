use sqlbabel_tree::operations::models::{DecimalType, Operation, PastType, Rounding};
use sqlbabel_tree::tree::models::{Node, Value};
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::ROUNDED_TWICE;
use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::postgres_divide;
use crate::writers::tests::test_types::DifferenceTestCase;

const RESULT: DecimalType = DecimalType {
    precision: 4,
    scale: 2,
};

#[test]
fn given_a_postgres_divide_rounded_twice_when_writing_then_only_postgres_has_it_without_a_name() {
    let rounded = || Node::Operation {
        operation: Operation::RoundQuotient {
            digits: 2,
            rounding: Rounding::HalfAwayFromZero,
            result: RESULT,
        },
        operands: vec![postgres_divide(Node::Value(Value::Integer(1)))],
    };
    let negated = || Node::Operation {
        operation: Operation::Negate {
            value: RESULT,
            past: PastType::Error,
        },
        operands: vec![rounded()],
    };
    let test_cases = [
        DifferenceTestCase {
            description: "PostgreSQL rounds twice itself",
            node: rounded(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "one rounding is named elsewhere",
            node: rounded(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![ROUNDED_TWICE]),
        },
        DifferenceTestCase {
            description: "strict refuses one rounding",
            node: rounded(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "round a PostgreSQL divide",
                difference: ROUNDED_TWICE.name,
            }),
        },
        DifferenceTestCase {
            description: "a calculation around it could make the gap larger",
            node: negated(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "round a PostgreSQL divide",
            }),
        },
        DifferenceTestCase {
            description: "PostgreSQL calculates with its own",
            node: negated(),
            warehouse: Warehouse::Postgres,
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

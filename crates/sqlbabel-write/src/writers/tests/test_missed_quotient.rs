use sqlbabel_tree::operations::models::{
    DecimalType, Hides, NumberType, OnZero, Operation, RemainderFails, RemainderSign,
};
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::{MISSED_LARGE, MISSED_ZERO, TOO_LARGE};
use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::plain_column;
use crate::writers::tests::test_types::DifferenceTestCase;

const NUMERIC: NumberType = NumberType::Decimal(DecimalType {
    precision: 38,
    scale: 9,
});
const SHORT: NumberType = NumberType::Decimal(DecimalType {
    precision: 10,
    scale: 2,
});

#[test]
fn given_a_numeric_quotient_inside_safe_mod_when_it_can_be_too_large_then_that_is_named_too() {
    let inside_safe_mod = |operation: Operation| Node::Operation {
        operation: Operation::MayHideFailure(Hides::BesideNullNotZero),
        operands: vec![Node::Operation {
            operation: Operation::Remainder {
                dividend: NUMERIC,
                divisor: NUMERIC,
                result: NUMERIC,
                sign: RemainderSign::Dividend,
                on_zero: OnZero::Null,
                fails: RemainderFails::Never,
            },
            operands: vec![
                Node::Operation {
                    operation,
                    operands: vec![plain_column("a"), plain_column("b")],
                },
                plain_column("c"),
            ],
        }],
    };
    let quotient = |side: NumberType| {
        inside_safe_mod(Operation::WholeDivide {
            dividend: side,
            divisor: side,
            result: NUMERIC,
            on_zero: OnZero::Error,
        })
    };
    let remainder = || {
        inside_safe_mod(Operation::Remainder {
            dividend: NUMERIC,
            divisor: NUMERIC,
            result: NUMERIC,
            sign: RemainderSign::Dividend,
            on_zero: OnZero::Error,
            fails: RemainderFails::Never,
        })
    };
    let test_cases = [
        DifferenceTestCase {
            description: "a quotient that can be too large",
            node: quotient(NUMERIC),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![TOO_LARGE, MISSED_ZERO, MISSED_LARGE]),
        },
        DifferenceTestCase {
            description: "a quotient that always fits",
            node: quotient(SHORT),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MISSED_ZERO]),
        },
        DifferenceTestCase {
            description: "a remainder is never too large",
            node: remainder(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![MISSED_ZERO]),
        },
        DifferenceTestCase {
            description: "strict refuses it",
            node: quotient(NUMERIC),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "failure that may go unnoticed",
                difference: MISSED_ZERO.name,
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

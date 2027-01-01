use sqlbabel_tree::operations::models::{FloatOnZero, FloatWidth, Operation, Operator, PastFloat};
use sqlbabel_tree::tree::models::{Node, Value};
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::{
    FLOAT_LIMITS, HIDDEN_LIMITS, MATHS_DIGITS, MISSED_LARGE, POWER_DIGITS,
};
use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::{plain_column, safe_cosecant, safe_power};
use crate::writers::tests::test_types::DifferenceTestCase;

#[test]
fn given_a_side_that_does_not_fit_when_its_divide_can_be_null_then_that_is_named_and_strict_refuses_it()
 {
    let sum = |operator: Operator, sides: [Node; 2], past: PastFloat| Node::Operation {
        operation: Operation::FloatArithmetic {
            operator,
            width: FloatWidth::Double,
            past,
        },
        operands: sides.to_vec(),
    };
    let divide = |dividend: Node, divisor: Node, past: PastFloat| Node::Operation {
        operation: Operation::FloatDivide {
            width: FloatWidth::Double,
            on_zero: FloatOnZero::Null,
            past,
        },
        operands: vec![dividend, divisor],
    };
    let column = plain_column;
    let (postgres, bigquery) = (PastFloat::Error, PastFloat::ErrorOrZero);
    let twice = |past: PastFloat| sum(Operator::Add, [column("a"), column("a")], past);
    let square = |past: PastFloat| sum(Operator::Multiply, [column("a"), column("a")], past);
    let less_b = |left: Node| sum(Operator::Subtract, [left, column("b")], postgres);
    let number = || Node::Value(Value::Integer(1));
    let named = || Ok(vec![FLOAT_LIMITS, HIDDEN_LIMITS]);
    let only_limits = || Ok(vec![FLOAT_LIMITS]);
    let test_cases = [
        DifferenceTestCase {
            description: "a sum over another column",
            node: divide(twice(bigquery), column("b"), bigquery),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: named(),
        },
        DifferenceTestCase {
            description: "PostgreSQL fails too, where BigQuery may not notice",
            node: divide(twice(bigquery), column("b"), bigquery),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![FLOAT_LIMITS, MISSED_LARGE]),
        },
        DifferenceTestCase {
            description: "a sum with the divisor in it is NULL with it, and fits where it is 0",
            node: divide(less_b(column("a")), column("b"), postgres),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: only_limits(),
        },
        DifferenceTestCase {
            description: "a sum inside that one still hides its failure",
            node: divide(less_b(twice(postgres)), column("b"), postgres),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: named(),
        },
        DifferenceTestCase {
            description: "over a sum with the dividend in it",
            node: divide(column("b"), less_b(column("a")), postgres),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: only_limits(),
        },
        DifferenceTestCase {
            description: "a column over a sum",
            node: divide(column("b"), twice(postgres), postgres),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: named(),
        },
        DifferenceTestCase {
            description: "a number is never NULL over a sum",
            node: divide(number(), twice(postgres), postgres),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: only_limits(),
        },
        DifferenceTestCase {
            description: "1 over a sum too large is zero, which the next divide makes NULL",
            node: divide(
                number(),
                divide(number(), twice(bigquery), bigquery),
                bigquery,
            ),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: named(),
        },
        DifferenceTestCase {
            description: "a divide of a sum too large stays infinite",
            node: divide(
                number(),
                divide(twice(bigquery), number(), bigquery),
                bigquery,
            ),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: only_limits(),
        },
        DifferenceTestCase {
            description: "a product too close to zero becomes the zero that is made NULL",
            node: divide(number(), square(postgres), postgres),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: named(),
        },
        DifferenceTestCase {
            description: "BigQuery does not fail for one too close to zero",
            node: divide(number(), square(bigquery), bigquery),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: only_limits(),
        },
        DifferenceTestCase {
            description: "over a number that is not zero",
            node: divide(square(postgres), number(), postgres),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: only_limits(),
        },
        DifferenceTestCase {
            description: "strict refuses it",
            node: divide(twice(postgres), column("b"), postgres),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "divide floating-point numbers",
                difference: HIDDEN_LIMITS.name,
            }),
        },
        DifferenceTestCase {
            description: "strict still allows the sum with the divisor in it",
            node: divide(less_b(column("a")), column("b"), postgres),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: only_limits(),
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

#[test]
fn given_a_safe_function_that_is_null_for_a_zero_when_a_side_does_not_fit_then_that_is_named() {
    let around = |function: Node, sides: Vec<Node>| match function {
        Node::Operation { operation, .. } => Node::Operation {
            operation,
            operands: sides,
        },
        other => other,
    };
    let step = |operation: Operation, left: Node, right: Node| Node::Operation {
        operation,
        operands: vec![left, right],
    };
    let past = PastFloat::ErrorOrZero;
    let twice = || {
        step(
            Operation::FloatArithmetic {
                operator: Operator::Add,
                width: FloatWidth::Double,
                past,
            },
            plain_column("a"),
            plain_column("a"),
        )
    };
    let reciprocal = step(
        Operation::FloatDivide {
            width: FloatWidth::Double,
            on_zero: FloatOnZero::Error,
            past,
        },
        Node::Value(Value::Integer(1)),
        twice(),
    );
    let test_cases = [
        DifferenceTestCase {
            description: "a base beside a column that can be NULL",
            node: around(safe_power(), vec![twice(), plain_column("b")]),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![FLOAT_LIMITS, HIDDEN_LIMITS, POWER_DIGITS]),
        },
        DifferenceTestCase {
            description: "a cosecant of a sum too large is not NULL",
            node: around(safe_cosecant(), vec![twice()]),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![FLOAT_LIMITS, MATHS_DIGITS]),
        },
        DifferenceTestCase {
            description: "a cosecant of the zero that a reciprocal makes of it is",
            node: around(safe_cosecant(), vec![reciprocal]),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![FLOAT_LIMITS, HIDDEN_LIMITS, MATHS_DIGITS]),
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

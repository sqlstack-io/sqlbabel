use sqlbabel_tree::operations::models::{
    DecimalsRule, FloatWidth, Operation, Operator, PastFloat, Rounding, ZeroSign,
};
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::ROUNDED_HALVES;
use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::plain_column;
use crate::writers::tests::test_types::DifferenceTestCase;

#[test]
fn given_a_rounding_to_tens_when_writing_then_every_other_warehouse_is_named_for_a_text() {
    let rounded = |tens, rule| Node::Operation {
        operation: Operation::FloatRoundTens {
            tens,
            rounding: Rounding::HalfAwayFromZero,
            rule,
            zero: ZeroSign::Dropped,
        },
        operands: vec![plain_column("a")],
    };
    let scaled = Node::Operation {
        operation: Operation::FloatArithmetic {
            operator: Operator::Multiply,
            width: FloatWidth::Double,
            past: PastFloat::InfinityOrZero,
        },
        operands: vec![rounded(2, DecimalsRule::AnyText), plain_column("b")],
    };
    let test_cases = [
        DifferenceTestCase {
            description: "the nearest ten is exact",
            node: rounded(1, DecimalsRule::Exact),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "Databricks is the same as itself",
            node: rounded(2, DecimalsRule::AnyText),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "ClickHouse rounds the shortest text, which a written row does not",
            node: rounded(9, DecimalsRule::AnyText),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![ROUNDED_HALVES]),
        },
        DifferenceTestCase {
            description: "Snowflake rounds the number instead",
            node: rounded(2, DecimalsRule::AnyText),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![ROUNDED_HALVES]),
        },
        DifferenceTestCase {
            description: "strict refuses that",
            node: rounded(2, DecimalsRule::AnyText),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "round a floating-point number to tens",
                difference: ROUNDED_HALVES.name,
            }),
        },
        DifferenceTestCase {
            description: "a multiply around it could make the gap larger",
            node: scaled,
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "round a floating-point number to tens",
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

#[test]
fn given_halves_to_even_when_writing_then_a_text_is_exact_only_where_the_target_rounds_it() {
    let rounded = |rule, zero| Node::Operation {
        operation: Operation::FloatRoundDecimals {
            width: FloatWidth::Double,
            decimals: 2,
            rounding: Rounding::HalfToEven,
            rule,
            zero,
        },
        operands: vec![plain_column("a")],
    };
    let text = || rounded(DecimalsRule::ShortestText, ZeroSign::Dropped);
    let product = || rounded(DecimalsRule::Product, ZeroSign::Kept);
    let test_cases = [
        DifferenceTestCase {
            description: "PostgreSQL rounds the same text",
            node: text(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "BigQuery rounds the stored number",
            node: text(),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![ROUNDED_HALVES]),
        },
        DifferenceTestCase {
            description: "only DuckDB looks at the product",
            node: product(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "so strict refuses it elsewhere",
            node: product(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Err(Refusal::OnlyWithDifference {
                operation: "round a floating-point number to decimals",
                difference: ROUNDED_HALVES.name,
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

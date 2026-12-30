use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{Node, Value};
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::main::write::write;
use crate::writers::tests::test_types::MissingRecipeTestCase;

const DIGIT: DecimalType = DecimalType {
    precision: 1,
    scale: 0,
};

#[test]
fn given_an_operation_without_a_recipe_when_writing_then_refuses() {
    let test_cases = [
        MissingRecipeTestCase {
            description: "Snowflake",
            warehouse: Warehouse::Snowflake,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
        MissingRecipeTestCase {
            description: "Databricks",
            warehouse: Warehouse::Databricks,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
        MissingRecipeTestCase {
            description: "BigQuery",
            warehouse: Warehouse::BigQuery,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
        MissingRecipeTestCase {
            description: "PostgreSQL",
            warehouse: Warehouse::Postgres,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
        MissingRecipeTestCase {
            description: "ClickHouse",
            warehouse: Warehouse::ClickHouse,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
        MissingRecipeTestCase {
            description: "DuckDB",
            warehouse: Warehouse::DuckDb,
            expected_refusal: Refusal::NoRecipe {
                operation: "exact divide",
            },
        },
    ];
    let divide = Node::Operation {
        operation: Operation::ExactDivide {
            dividend: DIGIT,
            divisor: DIGIT,
            result: DivideResult::Fixed(DecimalType {
                precision: 7,
                scale: 6,
            }),
            rounding: Rounding::HalfToEven,
            on_zero: OnZero::Error,
        },
        operands: vec![
            Node::Value(Value::Integer(1)),
            Node::Value(Value::Integer(3)),
        ],
    };

    for test_case in test_cases {
        assert_eq!(
            write(&divide, test_case.warehouse),
            Err(test_case.expected_refusal),
            "{}",
            test_case.description
        );
    }
}

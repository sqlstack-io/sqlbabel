use sqlbabel_tree::operations::models::{
    DecimalType, FloatDivisor, FloatOnZero, FloatRemainderRule, FloatSource, FloatWidth,
    NumberType, Operation, PastFloat, ToFloatRule,
};
use sqlbabel_tree::tree::models::{DecimalConstant, Node, Value};
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::{FLOAT_LIMITS, ZERO_SIGN};
use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::{DIGIT, as_float, float_remainder, plain_column};
use crate::writers::tests::test_types::DifferenceTestCase;

#[test]
fn given_a_floating_point_remainder_when_writing_then_the_two_rules_never_stand_for_each_other() {
    let whole = |number: i64| {
        as_float(
            Node::Value(Value::Integer(number)),
            NumberType::Decimal(DIGIT),
            ToFloatRule::Nearest,
        )
    };
    let power = |exponent: i16| {
        FloatRemainderRule::Exact(FloatWidth::Double, FloatDivisor::PowerOfTwo(exponent))
    };
    let exact = || {
        float_remainder(
            FloatRemainderRule::Exact(FloatWidth::Double, FloatDivisor::Any),
            plain_column("b"),
        )
    };
    let by_eight = |exponent: i16| float_remainder(power(exponent), whole(-8));
    let near_two = |width: FloatWidth| {
        let kind = DecimalType {
            precision: 9,
            scale: 8,
        };
        let divisor = Node::Operation {
            operation: Operation::ToFloat {
                value: FloatSource::Exact(NumberType::Decimal(kind)),
                width,
                rule: ToFloatRule::Nearest,
            },
            operands: vec![Node::Value(Value::Decimal(DecimalConstant {
                unscaled: 200_000_001,
                scale: 8,
            }))],
        };
        float_remainder(
            FloatRemainderRule::Exact(width, FloatDivisor::PowerOfTwo(1)),
            divisor,
        )
    };
    let unknown = || float_remainder(power(3), plain_column("b"));
    let divided = || {
        float_remainder(
            FloatRemainderRule::Divided(PastFloat::InfinityOrZero),
            plain_column("b"),
        )
    };
    let with_divisor = || float_remainder(FloatRemainderRule::ExactPlusDivisor, plain_column("b"));
    let with_size = || Node::Operation {
        operation: Operation::FloatRemainder {
            rule: FloatRemainderRule::DividedPlusSize(PastFloat::InfinityOrZero),
            on_zero: FloatOnZero::InfinityOrNan,
        },
        operands: vec![plain_column("a"), plain_column("b")],
    };
    let test_cases = [
        DifferenceTestCase {
            description: "DuckDb has an exact one",
            node: exact(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "Databricks has an exact one",
            node: exact(),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "BigQuery has none, and no difference allows one",
            node: exact(),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "remainder of floating-point numbers",
            }),
        },
        DifferenceTestCase {
            description: "BigQuery gives the same number over a written power of two",
            node: by_eight(3),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![ZERO_SIGN]),
        },
        DifferenceTestCase {
            description: "ClickHouse has none, and no difference allows one",
            node: exact(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "remainder of floating-point numbers",
            }),
        },
        DifferenceTestCase {
            description: "ClickHouse is exact over a written power of two",
            node: by_eight(3),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "Postgres has none, and no difference allows one",
            node: exact(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "remainder of floating-point numbers",
            }),
        },
        DifferenceTestCase {
            description: "Postgres is exact over a written power of two",
            node: by_eight(3),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "Snowflake has none, and no difference allows one",
            node: exact(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "remainder of floating-point numbers",
            }),
        },
        DifferenceTestCase {
            description: "Snowflake is exact over a written power of two",
            node: by_eight(3),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a power that is not the divisor's",
            node: by_eight(2),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::WrongOperands {
                operation: "remainder of floating-point numbers",
                given: 2,
            }),
        },
        DifferenceTestCase {
            description: "the same where the power is not used",
            node: by_eight(2),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::WrongOperands {
                operation: "remainder of floating-point numbers",
                given: 2,
            }),
        },
        DifferenceTestCase {
            description: "2.00000001 is 2 in 32 bits",
            node: near_two(FloatWidth::Single),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "and is not 2 in 64 bits",
            node: near_two(FloatWidth::Double),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::WrongOperands {
                operation: "remainder of floating-point numbers",
                given: 2,
            }),
        },
        DifferenceTestCase {
            description: "a power named for a column",
            node: unknown(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::WrongOperands {
                operation: "remainder of floating-point numbers",
                given: 2,
            }),
        },
        DifferenceTestCase {
            description: "DuckDb adds the divisor as Databricks does",
            node: with_divisor(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "ClickHouse adds its size instead, and no difference allows that",
            node: with_divisor(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Allowed,
            expected_differences: Err(Refusal::NoRecipe {
                operation: "remainder of floating-point numbers",
            }),
        },
        DifferenceTestCase {
            description: "ClickHouse adds its size itself",
            node: with_size(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "Databricks writes that out",
            node: with_size(),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a step can fail past the limits on Postgres there too",
            node: with_size(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![FLOAT_LIMITS]),
        },
        DifferenceTestCase {
            description: "the divided one is the same on DuckDb",
            node: divided(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "the divided one is the same on Databricks",
            node: divided(),
            warehouse: Warehouse::Databricks,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "the divided one is the same on ClickHouse",
            node: divided(),
            warehouse: Warehouse::ClickHouse,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "the divided one is the same on Snowflake",
            node: divided(),
            warehouse: Warehouse::Snowflake,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "a step can fail past the limits on Postgres, which is named",
            node: divided(),
            warehouse: Warehouse::Postgres,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![FLOAT_LIMITS]),
        },
        DifferenceTestCase {
            description: "a step can fail past the limits on BigQuery, which is named",
            node: divided(),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![FLOAT_LIMITS, ZERO_SIGN]),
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

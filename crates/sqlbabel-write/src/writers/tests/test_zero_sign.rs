use sqlbabel_tree::operations::models::{FloatWidth, Operation, Rounding, ZeroSign};
use sqlbabel_tree::tree::models::{DecimalConstant, DoubleConstant, Node, Value};
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::{FLOAT_LIMITS, POWER_DIGITS, ZERO_SIGN, ZERO_SIGN_INSIDE};
use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::{float_divide, float_power, plain_column};
use crate::writers::tests::test_types::DifferenceTestCase;

#[test]
fn given_a_zero_that_bigquery_may_give_either_sign_when_writing_then_strict_refuses_only_a_changed_number()
 {
    let one = || {
        Node::Value(Value::Double(DoubleConstant {
            bits: 1.0_f64.to_bits(),
        }))
    };
    let rounded = || Node::Operation {
        operation: Operation::FloatRound {
            width: FloatWidth::Double,
            rounding: Rounding::HalfAwayFromZero,
            zero: ZeroSign::Kept,
        },
        operands: vec![plain_column("a")],
    };
    let size = |node: Node| Node::Operation {
        operation: Operation::FloatAbsolute(FloatWidth::Double),
        operands: vec![node],
    };
    let from_bigquery = |node: Node| Node::Operation {
        operation: Operation::MayLoseZeroSign,
        operands: vec![node],
    };
    let refused = || {
        Err(Refusal::OnlyWithDifference {
            operation: "zero that may lose its sign",
            difference: ZERO_SIGN_INSIDE.name,
        })
    };
    let written = |unscaled: i128, scale: u8| {
        Node::Value(Value::Decimal(DecimalConstant { unscaled, scale }))
    };
    let float = |number: f64| {
        Node::Value(Value::Double(DoubleConstant {
            bits: number.to_bits(),
        }))
    };
    let test_cases = [
        DifferenceTestCase {
            description: "strict lists a zero from BigQuery",
            node: from_bigquery(rounded()),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![ZERO_SIGN]),
        },
        DifferenceTestCase {
            description: "strict lists a zero on its way to BigQuery",
            node: rounded(),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![ZERO_SIGN]),
        },
        DifferenceTestCase {
            description: "BigQuery's own answers are its own",
            node: from_bigquery(rounded()),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "no other warehouse loses a sign",
            node: rounded(),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "strict refuses an infinity that takes the sign, from BigQuery",
            node: from_bigquery(float_divide(one(), rounded())),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Refused,
            expected_differences: refused(),
        },
        DifferenceTestCase {
            description: "and on its way to BigQuery",
            node: float_divide(one(), rounded()),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: refused(),
        },
        DifferenceTestCase {
            description: "both are named where differences are allowed",
            node: from_bigquery(float_divide(one(), rounded())),
            warehouse: Warehouse::DuckDb,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![ZERO_SIGN_INSIDE, ZERO_SIGN]),
        },
        DifferenceTestCase {
            description: "a divisor without its sign gives one infinity, and only a small answer a zero",
            node: float_divide(one(), size(rounded())),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![ZERO_SIGN]),
        },
        DifferenceTestCase {
            description: "an answer without its sign has nothing to lose",
            node: size(rounded()),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Refused,
            expected_differences: Ok(vec![]),
        },
        DifferenceTestCase {
            description: "-1.00000000000000001 is -1 in floating point",
            node: float_power(rounded(), written(-100_000_000_000_000_001, 17)),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![
                POWER_DIGITS,
                FLOAT_LIMITS,
                ZERO_SIGN_INSIDE,
                ZERO_SIGN,
            ]),
        },
        DifferenceTestCase {
            description: "3.00000000000000001 is 3",
            node: float_power(rounded(), written(300_000_000_000_000_001, 17)),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![POWER_DIGITS, FLOAT_LIMITS, ZERO_SIGN]),
        },
        DifferenceTestCase {
            description: "-1.000000000000001 stays a fraction",
            node: float_power(rounded(), written(-1_000_000_000_000_001, 15)),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![POWER_DIGITS, FLOAT_LIMITS]),
        },
        DifferenceTestCase {
            description: "-2 is even",
            node: float_power(rounded(), float(-2.0)),
            warehouse: Warehouse::BigQuery,
            allowed: Differences::Allowed,
            expected_differences: Ok(vec![POWER_DIGITS, FLOAT_LIMITS]),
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

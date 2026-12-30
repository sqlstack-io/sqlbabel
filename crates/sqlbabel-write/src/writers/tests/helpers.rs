use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{DecimalConstant, Node, Value};

pub(crate) const DIGIT: DecimalType = DecimalType {
    precision: 1,
    scale: 0,
};

/// PostgreSQL's own divide, whose values decide its decimals.
pub(crate) fn postgres_divide(dividend: Node) -> Node {
    Node::Operation {
        operation: Operation::ExactDivide {
            dividend: DIGIT,
            divisor: DIGIT,
            result: DivideResult::NumericQuotientScale,
            rounding: Rounding::HalfAwayFromZero,
            on_zero: OnZero::Error,
        },
        operands: vec![dividend, Node::Value(Value::Integer(3))],
    }
}

/// A divide of 99999.9999 at most, kept to one decimal and `whole` digits before the point.
pub(crate) fn divide_to_one_decimal(whole: u8) -> Node {
    Node::Operation {
        operation: Operation::ExactDivide {
            dividend: DecimalType {
                precision: 9,
                scale: 4,
            },
            divisor: DecimalType {
                precision: 5,
                scale: 0,
            },
            result: DivideResult::Fixed(DecimalType {
                precision: whole + 1,
                scale: 1,
            }),
            rounding: Rounding::HalfToEven,
            on_zero: OnZero::Error,
        },
        operands: vec![
            Node::Value(Value::Decimal(DecimalConstant {
                unscaled: 999_999_999,
                scale: 4,
            })),
            Node::Value(Value::Integer(1)),
        ],
    }
}

/// ClickHouse's own divide, two decimals cut off.
pub(crate) fn clickhouse_divide(on_zero: OnZero, dividend: Node) -> Node {
    let kind = DecimalType {
        precision: 9,
        scale: 2,
    };
    Node::Operation {
        operation: Operation::ExactDivide {
            dividend: kind,
            divisor: DIGIT,
            result: DivideResult::Fixed(kind),
            rounding: Rounding::TowardZero,
            on_zero,
        },
        operands: vec![dividend, Node::Value(Value::Integer(3))],
    }
}

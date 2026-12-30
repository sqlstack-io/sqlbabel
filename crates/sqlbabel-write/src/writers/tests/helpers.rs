use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{Node, Value};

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

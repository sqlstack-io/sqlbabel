use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{Node, Value};

pub(crate) const DIGIT: DecimalType = DecimalType {
    precision: 1,
    scale: 0,
};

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

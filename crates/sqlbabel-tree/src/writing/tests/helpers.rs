use crate::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use crate::tree::models::{Column, Node};

pub(crate) fn column(name: &str) -> Node {
    Node::Column(Column {
        relation: None,
        name: name.to_owned(),
    })
}

pub(crate) fn divide(left: Node, right: Node) -> Node {
    let decimal = DecimalType {
        precision: 10,
        scale: 2,
    };
    Node::Operation {
        operation: Operation::ExactDivide {
            dividend: decimal,
            divisor: decimal,
            result: DivideResult::Fixed(decimal),
            rounding: Rounding::HalfAwayFromZero,
            on_zero: OnZero::Error,
        },
        operands: vec![left, right],
    }
}

/// `depth` divides, each inside the next one's first operand.
pub(crate) fn nested(depth: usize) -> Node {
    (0..depth).fold(column("a"), |inner, _| divide(inner, column("b")))
}

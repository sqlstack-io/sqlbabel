use crate::operations::models::{
    DecimalType, DivideResult, FloatSource, FloatWidth, NumberType, OnZero, Operation, Rounding,
    ToFloatRule,
};
use crate::tree::models::{Column, Node};
use crate::writing::models::{Piece, Recipes};

/// A warehouse that never hides an error.
pub(crate) fn only(operation: fn(Operation) -> Option<Vec<Piece>>) -> Recipes {
    Recipes {
        operation,
        both_sides: None,
    }
}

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

/// A three-digit number turned into floating point.
pub(crate) fn as_float(value: Node) -> Node {
    Node::Operation {
        operation: Operation::ToFloat {
            value: FloatSource::Exact(NumberType::Decimal(DecimalType {
                precision: 3,
                scale: 0,
            })),
            width: FloatWidth::Double,
            rule: ToFloatRule::Nearest,
        },
        operands: vec![value],
    }
}

//! Floating point: `+`, `-`, `*`, `/` and a minus sign.

use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, Operation, Operator, PastFloat, ToFloatRule,
    WholeType,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// Whether an operation works in floating point: when either side is, and in every `/`. `operator` is `None` for a divide.
pub(crate) fn is_float(operator: Option<Operator>, left: Kind, right: Kind) -> bool {
    operator.is_none() || matches!(left, Kind::Float(_)) || matches!(right, Kind::Float(_))
}

/// The operation in floating point, or a divide when there is no `operator`. The other side becomes floating point first.
pub(crate) fn float_operation(
    operator: Option<Operator>,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let width = width(left_kind, right_kind);
    let past = PastFloat::InfinityOrZero;
    let node = Node::Operation {
        operation: match operator {
            Some(operator) => Operation::FloatArithmetic {
                operator,
                width,
                past,
            },
            None => Operation::FloatDivide {
                width,
                on_zero: FloatOnZero::InfinityOrNan,
                past,
            },
        },
        operands: vec![
            to_float(left, left_kind, width)?,
            to_float(right, right_kind, width)?,
        ],
    };
    Ok((node, Kind::Float(width)))
}

/// A minus sign.
pub(crate) fn float_negate(value: Node, width: FloatWidth) -> (Node, Kind) {
    let node = Node::Operation {
        operation: Operation::FloatNegate(width),
        operands: vec![value],
    };
    (node, Kind::Float(width))
}

/// The width an operation works in: 32 bits when a side has them and neither has 64.
fn width(left: Kind, right: Kind) -> FloatWidth {
    let sides = [left, right];
    if sides.contains(&Kind::Float(FloatWidth::Single))
        && !sides.contains(&Kind::Float(FloatWidth::Double))
    {
        FloatWidth::Single
    } else {
        FloatWidth::Double
    }
}

/// `node` in this width.
fn to_float(node: Node, kind: Kind, width: FloatWidth) -> Result<Node, Unread> {
    let (value, rule) = match kind {
        Kind::Float(own) if own == width => return Ok(node),
        Kind::Float(_) => (FloatSource::Single, ToFloatRule::Nearest),
        Kind::Decimal(decimal) => (
            FloatSource::Exact(NumberType::Decimal(decimal)),
            ToFloatRule::Nearest,
        ),
        Kind::Whole(whole) => (
            FloatSource::Exact(NumberType::Whole(whole)),
            ToFloatRule::Nearest,
        ),
        Kind::WholeNumber(number) => (
            FloatSource::Exact(NumberType::Whole(written_type(number))),
            ToFloatRule::Nearest,
        ),
        Kind::Other => return Err(Unread::UnsupportedTypes),
    };
    Ok(Node::Operation {
        operation: Operation::ToFloat { value, width, rule },
        operands: vec![node],
    })
}

/// The type of a whole number written in the query.
fn written_type(number: i64) -> WholeType {
    let small = (i64::from(i32::MIN)..=i64::from(i32::MAX)).contains(&number);
    WholeType {
        bits: if small { 32 } else { 64 },
        signed: true,
    }
}

//! Floating point: `+`, `-`, `*`, `/` and a minus sign.

use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, Operation, Operator, PastFloat, Rounding,
    ToFloatRule, ZeroSign,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// Whether `+`, `-`, `*` or `/` works in floating point: when either side is. `operator` is `None` for a divide.
pub(crate) fn is_float(left: Kind, right: Kind) -> bool {
    matches!(left, Kind::Float(_)) || matches!(right, Kind::Float(_))
}

/// The operation in floating point, or a divide when there is no `operator`. The other side becomes floating point first.
pub(crate) fn float_operation(
    operator: Option<Operator>,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let width = width(left_kind, right_kind);
    let past = PastFloat::Error;
    let node = Node::Operation {
        operation: match operator {
            Some(operator) => Operation::FloatArithmetic {
                operator,
                width,
                past,
            },
            None => Operation::FloatDivide {
                width,
                on_zero: FloatOnZero::ErrorUnlessNan,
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

/// Rounding to a whole number. Zero keeps its sign. Its `round` sends halves to even, though the one for decimals does not. 32-bit numbers are not read yet.
pub(crate) fn float_round(
    value: Node,
    width: FloatWidth,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    if width != FloatWidth::Double {
        return Err(Unread::UnsupportedTypes);
    }
    let rounding = match rounding {
        Rounding::HalfAwayFromZero => Rounding::HalfToEven,
        other => other,
    };
    let node = Node::Operation {
        operation: Operation::FloatRound {
            width,
            rounding,
            zero: ZeroSign::Kept,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Float(width)))
}

/// The width an operation works in: 32 bits only when both sides have them.
fn width(left: Kind, right: Kind) -> FloatWidth {
    if matches!(
        (left, right),
        (
            Kind::Float(FloatWidth::Single),
            Kind::Float(FloatWidth::Single)
        )
    ) {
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
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) => (
            FloatSource::Exact(NumberType::Whole(whole)),
            ToFloatRule::Nearest,
        ),
        Kind::Other => return Err(Unread::UnsupportedTypes),
    };
    Ok(Node::Operation {
        operation: Operation::ToFloat { value, width, rule },
        operands: vec![node],
    })
}

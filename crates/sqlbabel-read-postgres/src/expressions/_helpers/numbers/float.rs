//! Floating point: `+`, `-`, `*`, `/` and a minus sign.

use sqlbabel_tree::operations::main::sql::float_on_zero::float_on_zero;
use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, OnZero, Operation, Operator, PastFloat,
    Rounding, ToFloatRule, ZeroSign,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// Whether `+`, `-`, `*` or `/` works in floating point: when either side is. `operator` is `None` for a divide.
pub(crate) fn is_float(left: Kind, right: Kind) -> bool {
    matches!(left, Kind::Float(_)) || matches!(right, Kind::Float(_))
}

/// `+`, `-` or `*` in floating point. The other side becomes floating point first.
pub(crate) fn float_arithmetic(
    operator: Operator,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let width = width(left_kind, right_kind);
    let past = PastFloat::Error;
    let node = between(
        Operation::FloatArithmetic {
            operator,
            width,
            past,
        },
        to_float(left, left_kind, width)?,
        to_float(right, right_kind, width)?,
    );
    Ok((node, Kind::Float(width)))
}

/// A divide in floating point, with what the SQL around it asks for on zero. In 32 bits one that does not fail on zero is not read yet.
pub(crate) fn float_divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let width = width(left_kind, right_kind);
    let past = PastFloat::Error;
    let on_zero = float_on_zero(on_zero, FloatOnZero::ErrorUnlessNan);
    if width != FloatWidth::Double && on_zero != FloatOnZero::ErrorUnlessNan {
        return Err(Unread::UnsupportedTypes);
    }
    let node = between(
        Operation::FloatDivide {
            width,
            on_zero,
            past,
        },
        to_float(left, left_kind, width)?,
        to_float(right, right_kind, width)?,
    );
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

/// Rounding to a whole number. Zero keeps its sign. Its `round` sends halves to even, though the one for decimals does not. A 32-bit number becomes a 64-bit one first.
pub(crate) fn float_round(
    value: Node,
    width: FloatWidth,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    let value = to_float(value, Kind::Float(width), FloatWidth::Double)?;
    let width = FloatWidth::Double;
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
pub(crate) fn to_float(node: Node, kind: Kind, width: FloatWidth) -> Result<Node, Unread> {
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

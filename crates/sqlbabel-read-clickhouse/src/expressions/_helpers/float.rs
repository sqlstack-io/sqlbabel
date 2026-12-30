//! Floating point: `+`, `-`, `*`, `/` and a minus sign.

use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, Operation, Operator, PastFloat, ToFloatRule,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::models::Kind;

/// The most digits a decimal has when its digits and its power of ten are exact in 64 bits, so ClickHouse gives the nearest number.
const AGREED_PRECISION: u8 = 15;

/// Whether an operation works in floating point: when either side is, and in a divide of two whole numbers. `operator` is `None` for a divide.
pub(crate) fn is_float(operator: Option<Operator>, left: Kind, right: Kind) -> bool {
    let whole = |kind: Kind| matches!(kind, Kind::Whole(_) | Kind::WholeNumber(..));
    matches!(left, Kind::Float(_))
        || matches!(right, Kind::Float(_))
        || operator.is_none() && whole(left) && whole(right)
}

/// The operation in floating point, or a divide when there is no `operator`. The other side becomes floating point first.
pub(crate) fn float_operation(
    operator: Option<Operator>,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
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

/// `node` in this width.
fn to_float(node: Node, kind: Kind, width: FloatWidth) -> Result<Node, Unread> {
    let (value, rule) = match kind {
        Kind::Float(FloatWidth::Double) => return Ok(node),
        Kind::Float(FloatWidth::Single) => (FloatSource::Single, ToFloatRule::Nearest),
        Kind::Decimal(decimal) if decimal.precision > AGREED_PRECISION => (
            FloatSource::Exact(NumberType::Decimal(decimal)),
            ToFloatRule::DigitsThenDivide,
        ),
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

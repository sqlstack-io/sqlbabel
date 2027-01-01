//! Floating point: `+`, `-`, `*`, `/` and a minus sign.

use sqlbabel_tree::operations::main::sql::float_on_zero::float_on_zero;
use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, OnZero, Operation, Operator, PastFloat,
    Rounding, ToFloatRule, ZeroSign,
};
use sqlbabel_tree::tree::main::shapes::float_remainder as remainder_node;
use sqlbabel_tree::tree::models::{ColumnType as Kind, DoubleConstant, Node, Unread, Value};

use crate::expressions::_helpers::operators::hidden::between;

/// The most digits after or before the point that a floating-point number is rounded to here. Snowflake was measured with up to 9.
const MOST_FLOAT_DECIMALS: u8 = 9;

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
    let width = FloatWidth::Double;
    let past = PastFloat::InfinityOrZero;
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

/// A divide in floating point, with what the SQL around it asks for on zero.
pub(crate) fn float_divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
    let past = PastFloat::InfinityOrZero;
    let on_zero = float_on_zero(on_zero, FloatOnZero::Error);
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

/// `%` between two 64-bit numbers, which divides first. A number written in the query may be of any type. No other type was measured, so none is read.
pub(crate) fn float_remainder(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
    let is_known =
        |node: &Node, kind: Kind| kind == Kind::Float(width) || matches!(node, Node::Value(_));
    if !is_known(&left, left_kind) || !is_known(&right, right_kind) {
        return Err(Unread::UnsupportedTypes);
    }
    let node = remainder_node::float_remainder(
        false,
        float_on_zero(on_zero, FloatOnZero::Error),
        to_float(left, left_kind, width)?,
        to_float(right, right_kind, width)?,
    )?;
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

/// Rounding to a whole number. Its functions give a zero without a sign. 32-bit numbers are not read yet.
pub(crate) fn float_round(
    value: Node,
    width: FloatWidth,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    if width != FloatWidth::Double {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::FloatRound {
            width,
            rounding,
            zero: ZeroSign::Dropped,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Float(width)))
}

/// Rounding with digits. Snowflake multiplies by a power of ten, which is below 1 for tens, rounds to a whole number and divides by it again. Too large a product stays infinite.
pub(crate) fn float_round_digits(
    (value, width): (Node, FloatWidth),
    digits: i8,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    let size = digits.unsigned_abs();
    if width != FloatWidth::Double || !(1..=MOST_FLOAT_DECIMALS).contains(&size) {
        return Err(Unread::UnsupportedTypes);
    }
    let past = PastFloat::InfinityOrZero;
    let multiply = |left: Node, right: Node| Node::Operation {
        operation: Operation::FloatArithmetic {
            operator: Operator::Multiply,
            width,
            past,
        },
        operands: vec![left, right],
    };
    let divide = |left: Node, right: Node| Node::Operation {
        operation: Operation::FloatDivide {
            width,
            on_zero: FloatOnZero::Error,
            past,
        },
        operands: vec![left, right],
    };
    let power = || {
        let power = 10_f64.powi(size.into());
        Node::Value(Value::Double(DoubleConstant {
            bits: if digits > 0 { power } else { power.recip() }.to_bits(),
        }))
    };
    let (whole, _) = float_round(multiply(value, power()), width, rounding)?;
    Ok((divide(whole, power()), Kind::Float(width)))
}

/// `node` in this width.
pub(crate) fn to_float(node: Node, kind: Kind, width: FloatWidth) -> Result<Node, Unread> {
    let (value, rule) = match kind {
        Kind::Float(_) => return Ok(node),
        Kind::Decimal(decimal) => (
            FloatSource::Exact(NumberType::Decimal(decimal)),
            ToFloatRule::Nearest,
        ),
        Kind::Whole(_) | Kind::FloatList(_) | Kind::Other => return Err(Unread::UnsupportedTypes),
    };
    Ok(Node::Operation {
        operation: Operation::ToFloat { value, width, rule },
        operands: vec![node],
    })
}

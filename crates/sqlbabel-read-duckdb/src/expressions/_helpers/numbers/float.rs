//! Floating point: `+`, `-`, `*`, `/` and a minus sign.

use sqlbabel_tree::operations::main::sql::float_on_zero::float_on_zero;
use sqlbabel_tree::operations::models::{
    DecimalsRule, FloatDivisor, FloatOnZero, FloatRemainderRule, FloatSource, FloatWidth,
    NumberType, OnZero, Operation, Operator, PastFloat, Rounding, ToFloatRule, ZeroSign,
};
use sqlbabel_tree::tree::main::shapes::single_round_digits::single_round_digits;
use sqlbabel_tree::tree::main::shapes::{
    float_remainder as remainder_node, float_round_digits as rounded_node,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::whole::written_type;
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// The most digits after or before the point that a floating-point number is rounded to here.
const MOST_FLOAT_DECIMALS: u8 = 9;

/// Whether an operation works in floating point: when either side is, and in every `/`. `operator` is `None` for a divide.
pub(crate) fn is_float(operator: Option<Operator>, left: Kind, right: Kind) -> bool {
    operator.is_none() || matches!(left, Kind::Float(_)) || matches!(right, Kind::Float(_))
}

/// `+`, `-` or `*` in floating point. The other side becomes floating point first.
pub(crate) fn float_arithmetic(
    operator: Operator,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let width = width(left_kind, right_kind);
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
    let width = width(left_kind, right_kind);
    let past = PastFloat::InfinityOrZero;
    let on_zero = float_on_zero(on_zero, FloatOnZero::InfinityOrNan);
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

/// `fdiv`, which DuckDB writes out as `floor(left / right)`.
pub(crate) fn float_divide_down(
    left: (Node, Kind),
    right: (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let width = width(left.1, right.1);
    let (quotient, _) = float_divide(left, right, on_zero)?;
    float_round(quotient, width, Rounding::Down)
}

/// `%`, which is exact. It works and answers in 32 bits when a side has them and neither has 64.
pub(crate) fn float_remainder(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let width = width(left_kind, right_kind);
    let node = remainder_node::float_remainder(
        FloatRemainderRule::Exact(width, FloatDivisor::Any),
        float_on_zero(on_zero, FloatOnZero::InfinityOrNan),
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

/// Rounding to decimals. Up to 9 decimals were measured. In 32 bits it is the exact number that is rounded.
pub(crate) fn float_round_decimals(
    value: Node,
    width: FloatWidth,
    digits: i8,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    let decimals = match u8::try_from(digits) {
        Ok(decimals) if (1..=MOST_FLOAT_DECIMALS).contains(&decimals) => decimals,
        _ => return Err(Unread::UnsupportedTypes),
    };
    let rule = match width {
        FloatWidth::Double => DecimalsRule::Product,
        FloatWidth::Single => DecimalsRule::Exact,
    };
    let node = Node::Operation {
        operation: Operation::FloatRoundDecimals {
            width,
            decimals,
            rounding,
            rule,
            zero: ZeroSign::Kept,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Float(width)))
}

/// Rounding to tens, and cutting off after decimals, as far as was measured.
pub(crate) fn float_round_digits(
    (value, width): (Node, FloatWidth),
    digits: i8,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    if !(1..=MOST_FLOAT_DECIMALS).contains(&digits.unsigned_abs()) {
        return Err(Unread::UnsupportedTypes);
    }
    let zero = ZeroSign::Kept;
    let node = match width {
        FloatWidth::Double => {
            rounded_node::float_round_digits((value, width), digits, rounding, zero)
        }
        FloatWidth::Single => single_round_digits(value, digits, rounding, zero),
    };
    Ok((node, Kind::Float(width)))
}

/// Rounding to a whole number. Zero keeps its sign. The answer has the width of the number.
pub(crate) fn float_round(
    value: Node,
    width: FloatWidth,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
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
pub(crate) fn to_float(node: Node, kind: Kind, width: FloatWidth) -> Result<Node, Unread> {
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
        Kind::DoubleList | Kind::Other => return Err(Unread::UnsupportedTypes),
    };
    Ok(Node::Operation {
        operation: Operation::ToFloat { value, width, rule },
        operands: vec![node],
    })
}

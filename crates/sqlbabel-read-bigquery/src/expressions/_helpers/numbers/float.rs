//! Floating point: `+`, `-`, `*`, `/` and a minus sign.

use sqlbabel_tree::operations::main::sql::float_on_zero::float_on_zero;
use sqlbabel_tree::operations::models::{
    DecimalsRule, FloatOnZero, FloatSource, FloatWidth, NumberType, OnZero, Operation, Operator,
    PastFloat, Rounding, ToFloatRule, ZeroSign,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// The most decimals a floating-point number is rounded to here.
const MOST_FLOAT_DECIMALS: u8 = 9;

/// Whether an operation works in floating point: when either side is, in a divide without a NUMERIC, and with a number written with a point or an exponent unless the other side is a NUMERIC. `operator` is `None` for a divide.
pub(crate) fn is_float(operator: Option<Operator>, left: Kind, right: Kind) -> bool {
    let whole = |kind: Kind| matches!(kind, Kind::Whole(_) | Kind::WholeNumber(..));
    let written = |kind: Kind| matches!(kind, Kind::DecimalNumber(_) | Kind::DoubleNumber);
    matches!(left, Kind::Float(_))
        || matches!(right, Kind::Float(_))
        || (written(left) || whole(left))
            && (written(right) || whole(right))
            && (operator.is_none() || written(left) || written(right))
}

/// `+`, `-` or `*` in floating point. The other side becomes floating point first.
pub(crate) fn float_arithmetic(
    operator: Operator,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    past: PastFloat,
) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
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
    past: PastFloat,
) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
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

/// `IEEE_DIVIDE`, which turns both sides into floating point whatever they are, and answers infinity or NaN where `/` fails.
pub(crate) fn ieee_divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
    let node = between(
        Operation::FloatDivide {
            width,
            on_zero: FloatOnZero::InfinityOrNan,
            past: PastFloat::InfinityOrZero,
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

/// Rounding to decimals, halves away from zero, or toward zero for a column alone. Up to 9 decimals of a 64-bit number were measured.
pub(crate) fn float_round_decimals(
    value: Node,
    width: FloatWidth,
    digits: i8,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    let decimals = match (width, u8::try_from(digits)) {
        (FloatWidth::Double, Ok(decimals)) if (1..=MOST_FLOAT_DECIMALS).contains(&decimals) => {
            decimals
        }
        _ => return Err(Unread::UnsupportedTypes),
    };
    let was_measured = match rounding {
        Rounding::HalfAwayFromZero => true,
        Rounding::TowardZero => matches!(value, Node::Column(_)),
        Rounding::HalfToEven | Rounding::Down | Rounding::Up => false,
    };
    if !was_measured {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::FloatRoundDecimals {
            width: FloatWidth::Double,
            decimals,
            rounding,
            rule: DecimalsRule::Exact,
            zero: ZeroSign::Kept,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Float(width)))
}

/// Rounding to tens, halves away from zero or toward zero. Up to 9 digits were measured.
pub(crate) fn float_round_tens(
    value: Node,
    width: FloatWidth,
    digits: i8,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    let tens = digits.unsigned_abs();
    if width != FloatWidth::Double || tens > MOST_FLOAT_DECIMALS {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::FloatRoundTens {
            tens,
            rounding,
            rule: DecimalsRule::Exact,
            zero: ZeroSign::Kept,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Float(width)))
}

/// Rounding to a whole number. Zero keeps its sign. 32-bit numbers are not read yet.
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
            zero: ZeroSign::Kept,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Float(width)))
}

/// `node` in this width.
pub(crate) fn to_float(node: Node, kind: Kind, width: FloatWidth) -> Result<Node, Unread> {
    let (value, rule) = match kind {
        Kind::Float(_) | Kind::DoubleNumber => return Ok(node),
        Kind::Decimal(decimal) | Kind::DecimalNumber(decimal) => (
            FloatSource::Exact(NumberType::Decimal(decimal)),
            ToFloatRule::Nearest,
        ),
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) => (
            FloatSource::Exact(NumberType::Whole(whole)),
            ToFloatRule::Nearest,
        ),
        Kind::DoubleList | Kind::Other => return Err(Unread::UnsupportedTypes),
    };
    Ok(Node::Operation {
        operation: Operation::ToFloat { value, width, rule },
        operands: vec![node],
    })
}

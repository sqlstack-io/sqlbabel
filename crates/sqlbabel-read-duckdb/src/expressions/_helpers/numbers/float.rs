//! Floating point: `+`, `-`, `*`, `/` and a minus sign.

use sqlbabel_tree::operations::main::sql::float_on_zero::float_on_zero;
use sqlbabel_tree::operations::models::{
    DecimalsRule, FloatOnZero, FloatSource, FloatWidth, NumberType, OnZero, Operation, Operator,
    PastFloat, Replaces, Rounding, ToFloatRule, WorkedOut, ZeroSign,
};
use sqlbabel_tree::tree::main::shapes::float_remainder as remainder_node;
use sqlbabel_tree::tree::models::{DoubleConstant, Node, Unread, Value};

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

/// A divide in floating point, with what the SQL around it asks for on zero. In 32 bits one that gives NULL on zero is not read yet.
pub(crate) fn float_divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let width = width(left_kind, right_kind);
    let past = PastFloat::InfinityOrZero;
    let on_zero = float_on_zero(on_zero, FloatOnZero::InfinityOrNan);
    if width != FloatWidth::Double && on_zero != FloatOnZero::InfinityOrNan {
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

/// `%` between two 64-bit numbers, which is exact. A number written in the query may be of any type. No other type was measured, so none is read.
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
        true,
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

/// Rounding to decimals, halves away from zero. Up to 9 decimals of a 64-bit number were measured.
pub(crate) fn float_round_decimals(
    value: Node,
    width: FloatWidth,
    digits: i8,
) -> Result<(Node, Kind), Unread> {
    let decimals = match (width, u8::try_from(digits)) {
        (FloatWidth::Double, Ok(decimals)) if (1..=MOST_FLOAT_DECIMALS).contains(&decimals) => {
            decimals
        }
        _ => return Err(Unread::UnsupportedTypes),
    };
    let node = Node::Operation {
        operation: Operation::FloatRoundDecimals {
            decimals,
            rule: DecimalsRule::Product,
            zero: ZeroSign::Kept,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Float(width)))
}

/// Rounding to tens, and cutting off after decimals. DuckDB divides by a power of ten, rounds to a whole number and multiplies, or multiplies first for decimals. It gives back the number itself where a step is too large. Only a 64-bit number is read.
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
            on_zero: FloatOnZero::InfinityOrNan,
            past,
        },
        operands: vec![left, right],
    };
    let power = || {
        Node::Value(Value::Double(DoubleConstant {
            bits: 10_f64.powi(size.into()).to_bits(),
        }))
    };
    let node = if digits > 0 {
        let (whole, _) = float_round(multiply(value.clone(), power()), width, rounding)?;
        divide(whole, power())
    } else {
        let (whole, _) = float_round(divide(value.clone(), power()), width, rounding)?;
        multiply(whole, power())
    };
    let node = Node::Operation {
        operation: Operation::FloatReplace {
            width,
            replaces: Replaces::NotFiniteOrNull,
            worked_out: WorkedOut::Always,
        },
        operands: vec![node, value],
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

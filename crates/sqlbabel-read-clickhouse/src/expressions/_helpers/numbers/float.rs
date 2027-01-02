//! Floating point: `+`, `-`, `*`, `/` and a minus sign.

use sqlbabel_tree::operations::main::sql::float_on_zero::float_on_zero;
use sqlbabel_tree::operations::models::{
    FloatOnZero, FloatRemainderRule, FloatSource, FloatWidth, NumberType, OnZero, Operation,
    Operator, PastFloat, RemainderSign, Replaces, Rounding, ToFloatRule, WorkedOut, ZeroSign,
};
use sqlbabel_tree::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use sqlbabel_tree::tree::main::shapes::{
    float_remainder as remainder_node, float_round_digits as rounded_node,
};
use sqlbabel_tree::tree::models::{Node, Unread, Value};

use crate::expressions::models::Kind;

/// The most digits a decimal has when its digits and its power of ten are exact in 64 bits, so ClickHouse gives the nearest number.
const AGREED_PRECISION: u8 = 15;
/// The most digits that always fit in 64 bits, where ClickHouse rounds them only once.
const ONCE_ROUNDED_PRECISION: u8 = 19;
/// The most bits of a whole number that has one type together with a floating-point one, and with a 32-bit one that stays 32 bits.
const MIXED_BITS: u16 = 32;
const SINGLE_BITS: u16 = 16;
/// The most bits of a whole number that ClickHouse rounds only once, and that can be added to, taken from or multiplied by a floating-point one.
const ONCE_ROUNDED_BITS: u16 = 64;
/// The most digits after or before the point that a floating-point number is rounded to here, as far as was measured.
const MOST_FLOAT_DECIMALS: u8 = 9;

/// Whether an operation works in floating point: when either side is, and in a divide of two whole numbers. `operator` is `None` for a divide.
pub(crate) fn is_float(operator: Option<Operator>, left: Kind, right: Kind) -> bool {
    let whole = |kind: Kind| matches!(kind, Kind::Whole(_) | Kind::WholeNumber(..));
    matches!(left, Kind::Float(_))
        || matches!(right, Kind::Float(_))
        || operator.is_none() && whole(left) && whole(right)
}

/// `+`, `-` or `*` in floating point. The other side becomes floating point first.
pub(crate) fn float_arithmetic(
    operator: Operator,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    if is_long(left_kind) || is_long(right_kind) {
        return Err(Unread::UnsupportedTypes);
    }
    let width = FloatWidth::Double;
    let past = PastFloat::InfinityOrZero;
    let node = Node::Operation {
        operation: Operation::FloatArithmetic {
            operator,
            width,
            past,
        },
        operands: vec![
            to_float(left, left_kind, width)?,
            to_float(right, right_kind, width)?,
        ],
    };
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
    let on_zero = float_on_zero(on_zero, FloatOnZero::InfinityOrNan);
    let node = Node::Operation {
        operation: Operation::FloatDivide {
            width,
            on_zero,
            past,
        },
        operands: vec![
            to_float(left, left_kind, width)?,
            to_float(right, right_kind, width)?,
        ],
    };
    Ok((node, Kind::Float(width)))
}

/// `ifNotFinite`: the first number, or the second where the first is NaN, infinite or NULL. Both are always worked out. Beside a floating-point number, a whole number of 64 bits or a decimal gives an answer without one type, which is not read, and neither is one between whole numbers.
pub(crate) fn if_not_finite(
    (value, value_kind): (Node, Kind),
    (other, other_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let kinds = [value_kind, other_kind];
    let holds = |most: u16| {
        kinds.iter().all(|kind| match kind {
            Kind::Float(_) => true,
            Kind::Whole(whole) | Kind::WholeNumber(_, whole) => whole.bits <= most,
            Kind::Decimal(_) | Kind::DoubleList | Kind::Other => false,
        })
    };
    let is_float = kinds.iter().any(|kind| matches!(kind, Kind::Float(_)));
    if !is_float || !holds(MIXED_BITS) {
        return Err(Unread::UnsupportedTypes);
    }
    let is_double = kinds.contains(&Kind::Float(FloatWidth::Double));
    let width = if is_double || !holds(SINGLE_BITS) {
        FloatWidth::Double
    } else {
        FloatWidth::Single
    };
    let node = Node::Operation {
        operation: Operation::FloatReplace {
            width,
            replaces: Replaces::NotFiniteOrNull,
            worked_out: WorkedOut::Always,
        },
        operands: vec![
            in_width(value, value_kind, width)?,
            in_width(other, other_kind, width)?,
        ],
    };
    Ok((node, Kind::Float(width)))
}

/// `node` in this width, and as it is when it has it.
fn in_width(node: Node, kind: Kind, width: FloatWidth) -> Result<Node, Unread> {
    if kind == Kind::Float(width) {
        Ok(node)
    } else {
        to_float(node, kind, width)
    }
}

/// `%` in 64 bits, which divides first. Each side becomes a 64-bit number before that, also two 32-bit ones. Nothing around a `positiveModulo` that moves an answer up is read: it fails on some rows that have an answer, and whether NULL beside it hides that was not measured.
pub(crate) fn float_remainder(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    sign: RemainderSign,
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
    let past = PastFloat::InfinityOrZero;
    let moves_up = sign != RemainderSign::Dividend
        && moves_up((&left, left_kind), (&right, right_kind)).ok_or(Unread::UnsupportedTypes)?;
    let (rule, kind) = if moves_up {
        (FloatRemainderRule::DividedPlusSize(past), Kind::Other)
    } else {
        (FloatRemainderRule::Divided(past), Kind::Float(width))
    };
    let node = remainder_node::float_remainder(
        rule,
        float_on_zero(on_zero, FloatOnZero::InfinityOrNan),
        to_float(left, left_kind, width)?,
        to_float(right, right_kind, width)?,
    )?;
    Ok((node, kind))
}

/// Whether `positiveModulo` moves an answer below zero up, between a 64-bit floating-point column and another column or a written number. An unsigned dividend's answer stays as `%` gives it. `None` for what was not measured, and for a divisor that can be the lowest number of a type other than a 64-bit floating-point one, on which ClickHouse fails.
fn moves_up((left, left_kind): (&Node, Kind), (right, right_kind): (&Node, Kind)) -> Option<bool> {
    let double = Kind::Float(FloatWidth::Double);
    let is_short = |kind: Kind| matches!(kind, Kind::Decimal(decimal) if decimal.precision <= AGREED_PRECISION);
    match (left, right) {
        (Node::Column(_), Node::Column(_)) if left_kind == double => (right_kind == double
            || is_short(right_kind)
            || matches!(right_kind, Kind::Whole(whole) if !whole.signed && !is_long(right_kind)))
        .then_some(true),
        (Node::Column(_), Node::Value(_)) if left_kind == double => {
            (is_nonzero_number(right) && !is_lowest(right, right_kind)).then_some(true)
        }
        (_, Node::Column(_)) if right_kind == double => match (left, left_kind) {
            (Node::Column(_), Kind::Whole(whole)) if !is_long(left_kind) => Some(whole.signed),
            (Node::Value(_), Kind::WholeNumber(_, whole)) if !whole.signed => Some(false),
            (Node::Column(_), Kind::Float(_)) => Some(true),
            (Node::Column(_), _) if is_short(left_kind) => Some(true),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a written whole number is the lowest of its own type, such as -128.
fn is_lowest(number: &Node, kind: Kind) -> bool {
    matches!(
        (number, kind),
        (Node::Value(Value::Integer(number)), Kind::WholeNumber(_, whole))
            if whole.signed && number.unsigned_abs().checked_shr(u32::from(whole.bits) - 1) == Some(1) && *number < 0
    )
}

/// A minus sign.
pub(crate) fn float_negate(value: Node, width: FloatWidth) -> (Node, Kind) {
    let node = Node::Operation {
        operation: Operation::FloatNegate(width),
        operands: vec![value],
    };
    (node, Kind::Float(width))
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
            rounding: halves_to_even(rounding),
            zero: ZeroSign::Kept,
        },
        operands: vec![value],
    };
    Ok((node, Kind::Float(width)))
}

/// `round` of a floating-point number sends halves to even, though it does not for decimals.
fn halves_to_even(rounding: Rounding) -> Rounding {
    match rounding {
        Rounding::HalfAwayFromZero => Rounding::HalfToEven,
        other => other,
    }
}

/// Rounding with digits, as far as was measured. Only a 64-bit number is read.
pub(crate) fn float_round_digits(
    (value, width): (Node, FloatWidth),
    digits: i8,
    rounding: Rounding,
) -> Result<(Node, Kind), Unread> {
    if !(1..=MOST_FLOAT_DECIMALS).contains(&digits.unsigned_abs()) {
        return Err(Unread::UnsupportedTypes);
    }
    let node = rounded_node::float_round_digits(
        (value, width),
        digits,
        halves_to_even(rounding),
        ZeroSign::Kept,
    );
    Ok((node, Kind::Float(width)))
}

/// Whether `kind` is a whole number of more than 64 bits. ClickHouse only divides one with a floating-point number, and takes no power of one.
pub(crate) fn is_long(kind: Kind) -> bool {
    matches!(kind, Kind::Whole(whole) if whole.bits > ONCE_ROUNDED_BITS)
}

/// `node` in this width.
pub(crate) fn to_float(node: Node, kind: Kind, width: FloatWidth) -> Result<Node, Unread> {
    let (value, rule) = match kind {
        Kind::Float(own) if own == width => return Ok(node),
        Kind::Float(_) => (FloatSource::Single, ToFloatRule::Nearest),
        Kind::Decimal(decimal) => (
            FloatSource::Exact(NumberType::Decimal(decimal)),
            if decimal.precision <= AGREED_PRECISION {
                ToFloatRule::Nearest
            } else if decimal.precision <= ONCE_ROUNDED_PRECISION {
                ToFloatRule::DigitsThenDivide
            } else {
                ToFloatRule::LongDigitsThenDivide
            },
        ),
        Kind::Whole(whole) | Kind::WholeNumber(_, whole) => (
            FloatSource::Exact(NumberType::Whole(whole)),
            if is_long(kind) {
                ToFloatRule::LongDigitsThenDivide
            } else {
                ToFloatRule::Nearest
            },
        ),
        Kind::DoubleList | Kind::Other => return Err(Unread::UnsupportedTypes),
    };
    Ok(Node::Operation {
        operation: Operation::ToFloat { value, width, rule },
        operands: vec![node],
    })
}

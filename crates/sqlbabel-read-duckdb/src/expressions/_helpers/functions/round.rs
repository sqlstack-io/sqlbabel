//! Rounding functions on a decimal, a whole number or a floating-point one.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::main::exact::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::models::{
    DecimalType, FloatWidth, Operation, PastRounding, Rounding,
};
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread};

use crate::expressions::_helpers::numbers::float::{
    float_round, float_round_decimals, float_round_digits, to_float,
};
use crate::expressions::_helpers::numbers::whole::whole_round;
use crate::expressions::_helpers::reading::typed::{is_plain, typed};
use crate::expressions::models::Kind;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;
/// The most digits a rounding is read with.
const MOST_DIGITS: i8 = 38;
/// Each function and how it rounds.
const FUNCTIONS: [(&str, Rounding); 7] = [
    ("round", Rounding::HalfAwayFromZero),
    ("round_even", Rounding::HalfToEven),
    ("roundbankers", Rounding::HalfToEven),
    ("floor", Rounding::Down),
    ("ceil", Rounding::Up),
    ("ceiling", Rounding::Up),
    ("trunc", Rounding::TowardZero),
];

/// `round_even` needs its digits, and `floor` and `ceil` take none. Those two turn a whole number into floating point.
pub(crate) fn round(call: &Function, columns: &[TypedColumn]) -> Result<(Node, Kind), Unread> {
    let (_, rounding) = FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))
        .ok_or(Unread::Unsupported)?;
    let (value, digits) = match (call.args.as_slice(), rounding) {
        ([value], rounding) if rounding != Rounding::HalfToEven => (value, 0),
        (
            [value, digits],
            Rounding::HalfAwayFromZero | Rounding::HalfToEven | Rounding::TowardZero,
        ) => (value, digits_of(digits)?),
        _ => return Err(Unread::Unsupported),
    };
    let (node, kind) = typed(value, columns)?;
    let decimal = match kind {
        Kind::Decimal(decimal) => decimal,
        Kind::Whole(_) if matches!(rounding, Rounding::Down | Rounding::Up) => {
            let node = to_float(node, kind, FloatWidth::Double)?;
            return float_round(node, FloatWidth::Double, rounding);
        }
        Kind::Whole(whole) => return whole_round(node, whole, digits, rounding),
        Kind::Float(width) if digits == 0 => return float_round(node, width, rounding),
        Kind::Float(width) if digits < 0 || rounding == Rounding::TowardZero => {
            return float_round_digits((node, width), digits, rounding);
        }
        Kind::Float(width @ FloatWidth::Single) if rounding == Rounding::HalfToEven => {
            return float_round_digits((node, width), digits, rounding);
        }
        Kind::Float(width)
            if matches!(rounding, Rounding::HalfAwayFromZero | Rounding::HalfToEven) =>
        {
            return float_round_decimals(node, width, digits, rounding);
        }
        _ => return Err(Unread::UnsupportedTypes),
    };
    exact_rounded(decimal, digits, rounding).ok_or(Unread::Unsupported)?;
    let result = answer_type(decimal, digits, rounding);
    let node = Node::Operation {
        operation: Operation::Round {
            value: decimal,
            digits,
            rounding,
            result,
            past: PastRounding::Error,
        },
        operands: vec![node],
    };
    Ok((node, Kind::Decimal(result)))
}

/// As many digits as the value has. A number without decimals rounded before the point has one more.
fn answer_type(value: DecimalType, digits: i8, rounding: Rounding) -> DecimalType {
    let grows = value.scale == 0 && digits < 0 && rounding != Rounding::TowardZero;
    DecimalType {
        precision: value
            .precision
            .saturating_add(u8::from(grows))
            .min(MAX_PRECISION),
        scale: u8::try_from(digits).unwrap_or(0).min(value.scale),
    }
}

/// A number of digits written in the query. Past 38 either way some warehouses fail.
fn digits_of(written: &Expression) -> Result<i8, Unread> {
    let (literal, sign) = match written {
        Expression::Literal(literal) => (literal, 1),
        Expression::Neg(inner) => match &inner.this {
            Expression::Literal(literal) => (literal, -1),
            _ => return Err(Unread::Unsupported),
        },
        _ => return Err(Unread::Unsupported),
    };
    let Literal::Number(text) = literal.as_ref() else {
        return Err(Unread::Unsupported);
    };
    match text.parse::<i8>() {
        Ok(digits) if (0..=MOST_DIGITS).contains(&digits) => Ok(digits * sign),
        _ => Err(Unread::Unsupported),
    }
}

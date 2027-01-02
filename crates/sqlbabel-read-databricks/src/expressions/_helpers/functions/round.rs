//! Rounding functions on a decimal, a whole number or a floating-point one.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::main::exact::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::models::{
    DecimalType, FloatWidth, Operation, PastRounding, Rounding, ZeroSign,
};
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread};

use crate::expressions::_helpers::numbers::float::{
    BIGINT, float_round, float_round_decimals, float_round_tens, float_to_bigint, float_to_decimal,
    single_round, to_float,
};
use crate::expressions::_helpers::numbers::whole::{whole_as_decimal, whole_round};
use crate::expressions::_helpers::reading::typed::{is_plain, typed};
use crate::expressions::models::Kind;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;
/// The most digits a rounding is read with.
const MOST_DIGITS: i8 = 38;
/// Each function and how it rounds.
const FUNCTIONS: [(&str, Rounding); 5] = [
    ("round", Rounding::HalfAwayFromZero),
    ("bround", Rounding::HalfToEven),
    ("floor", Rounding::Down),
    ("ceil", Rounding::Up),
    ("ceiling", Rounding::Up),
];

/// Databricks has no function that cuts a number off. `round` and `bround` keep a whole number's type. `floor` and `ceil` make a BIGINT of it, or a decimal when they are given digits. They do the same to a floating-point number, and nothing around that decimal is read. `rint` always answers in 64 bits.
pub(crate) fn round(call: &Function, columns: &[TypedColumn]) -> Result<(Node, Kind), Unread> {
    if let ([value], true) = (call.args.as_slice(), is_plain(call, "rint")) {
        return match typed(value, columns)? {
            (node, kind @ Kind::Float(_)) => {
                let width = FloatWidth::Double;
                let node = to_float(node, kind, width)?;
                float_round(node, width, Rounding::HalfToEven, ZeroSign::Kept)
            }
            _ => Err(Unread::UnsupportedTypes),
        };
    }
    let (_, rounding) = FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))
        .ok_or(Unread::Unsupported)?;
    let (value, digits) = match call.args.as_slice() {
        [value] => (value, 0),
        [value, digits] => (value, digits_of(digits)?),
        _ => return Err(Unread::Unsupported),
    };
    let (node, kind) = typed(value, columns)?;
    let floors = matches!(rounding, Rounding::Down | Rounding::Up);
    let is_float = matches!(kind, Kind::Float(_));
    let (node, decimal) = match kind {
        Kind::Decimal(decimal) => (node, decimal),
        Kind::Whole(whole) if !floors => {
            return whole_round((node, whole), digits, rounding, whole);
        }
        Kind::Whole(whole) if call.args.len() == 1 => {
            return whole_round((node, whole), digits, rounding, BIGINT);
        }
        Kind::Whole(whole) => whole_as_decimal(node, whole)?,
        Kind::Float(width) if floors && call.args.len() == 1 => {
            return float_to_bigint(node, width, rounding);
        }
        Kind::Float(width) if !floors && digits == 0 => {
            return float_round(node, width, rounding, ZeroSign::Dropped);
        }
        Kind::Float(FloatWidth::Single)
            if !floors && (digits < 0 || rounding == Rounding::HalfToEven) =>
        {
            return single_round(node, digits, rounding);
        }
        Kind::Float(_) if !floors && digits < 0 => {
            return float_round_tens(node, digits, rounding);
        }
        Kind::Float(width) if !floors => {
            return float_round_decimals(node, width, digits, rounding);
        }
        Kind::Float(FloatWidth::Double) if floors => float_to_decimal(node)?,
        _ => return Err(Unread::UnsupportedTypes),
    };
    exact_rounded(decimal, digits, rounding).ok_or(Unread::Unsupported)?;
    let keeps_type = call.args.len() == 1 && floors;
    let result = answer_type(decimal, digits, keeps_type);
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
    if is_float {
        return Ok((node, Kind::Other));
    }
    Ok((node, Kind::Decimal(result)))
}

/// One digit more before the point. `floor` and `ceil` without digits keep the type of a number without decimals.
fn answer_type(value: DecimalType, digits: i8, keeps_type: bool) -> DecimalType {
    if keeps_type && value.scale == 0 {
        return value;
    }
    let scale = u8::try_from(digits).unwrap_or(0).min(value.scale);
    let whole = value.precision.saturating_sub(value.scale);
    DecimalType {
        precision: whole
            .saturating_add(scale)
            .saturating_add(1)
            .min(MAX_PRECISION),
        scale,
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

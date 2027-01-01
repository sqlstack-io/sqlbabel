//! Rounding functions on a decimal, a whole number or a floating-point one.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::main::exact::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::models::{DecimalType, Operation, PastRounding, Rounding};
use sqlbabel_tree::tree::main::may_pass_digits::may_pass_digits;
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread};

use crate::expressions::_helpers::numbers::float::{float_round, float_round_decimals};
use crate::expressions::_helpers::numbers::whole::whole_round;
use crate::expressions::_helpers::operators::divide::stored_digits;
use crate::expressions::_helpers::reading::typed::{is_plain, typed};
use crate::expressions::models::Kind;

/// The digits of 128 bits, the largest storage read here.
const MOST_STORED: u8 = 38;
/// The most digits a rounding is read with.
const MOST_DIGITS: i8 = 38;
/// Each function and how it rounds.
const FUNCTIONS: [(&str, Rounding); 7] = [
    ("round", Rounding::HalfAwayFromZero),
    ("roundBankers", Rounding::HalfToEven),
    ("floor", Rounding::Down),
    ("ceil", Rounding::Up),
    ("ceiling", Rounding::Up),
    ("trunc", Rounding::TowardZero),
    ("truncate", Rounding::TowardZero),
];

/// ClickHouse tells upper case from lower only in some names, and its own spellings are read here. In 128 bits a calculated number past 38 digits can round to one of the other sign without an error, which the tree says. `trunc` does not do that, and nor do 32 and 64 bits.
pub(crate) fn round(call: &Function, columns: &[TypedColumn]) -> Result<(Node, Kind), Unread> {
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
    let decimal = match kind {
        Kind::Decimal(decimal) => decimal,
        Kind::Whole(whole) => return whole_round(node, whole, digits, rounding),
        Kind::Float(width) if digits == 0 => return float_round(node, width, rounding),
        Kind::Float(width) if rounding == Rounding::HalfAwayFromZero => {
            return float_round_decimals(node, width, digits);
        }
        _ => return Err(Unread::UnsupportedTypes),
    };
    exact_rounded(decimal, digits, rounding).ok_or(Unread::Unsupported)?;
    let cuts = i16::from(digits) < i16::from(decimal.scale);
    let past = if cuts && rounding != Rounding::TowardZero && may_pass_digits(&node, MOST_STORED) {
        PastRounding::Wraps
    } else {
        PastRounding::Error
    };
    let result = answer_type(decimal)?;
    let node = Node::Operation {
        operation: Operation::Round {
            value: decimal,
            digits,
            rounding,
            result,
            past,
        },
        operands: vec![node],
    };
    Ok((node, Kind::Decimal(result)))
}

/// The value's decimals and as many digits as its storage holds, which is where a carried digit goes.
fn answer_type(value: DecimalType) -> Result<DecimalType, Unread> {
    Ok(DecimalType {
        precision: stored_digits(value.precision)?,
        scale: value.scale,
    })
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

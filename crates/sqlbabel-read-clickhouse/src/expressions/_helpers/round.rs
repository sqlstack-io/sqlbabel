//! Rounding functions on a decimal.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::main::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::models::{DecimalType, Operation, Rounding};
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread};

use crate::expressions::_helpers::divide::stored_digits;
use crate::expressions::_helpers::typed::{is_plain, typed};
use crate::expressions::models::Kind;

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

/// ClickHouse tells upper case from lower only in some names, and its own spellings are read here.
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
    let Kind::Decimal(decimal) = kind else {
        return Err(Unread::UnsupportedTypes);
    };
    exact_rounded(decimal, digits, rounding).ok_or(Unread::Unsupported)?;
    let result = answer_type(decimal)?;
    let node = Node::Operation {
        operation: Operation::Round {
            value: decimal,
            digits,
            rounding,
            result,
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

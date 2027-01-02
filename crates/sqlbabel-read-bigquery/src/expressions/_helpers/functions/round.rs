//! Rounding functions on a decimal, a whole number or a floating-point one.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::{Function, SetQuantifier};
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::main::exact::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::models::{
    DecimalType, FloatWidth, Operation, PastRounding, Rounding,
};
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread};

use crate::expressions::_helpers::numbers::float::{
    float_round, float_round_decimals, float_round_tens, to_float,
};
use crate::expressions::_helpers::operators::arithmetic::BIGNUMERIC;
use crate::expressions::_helpers::operators::divide::{NUMERIC, is_numeric};
use crate::expressions::_helpers::reading::typed::typed;
use crate::expressions::models::Kind;

/// The most digits a rounding is read with.
const MOST_DIGITS: i8 = 38;
/// Each function and how it rounds.
const FUNCTIONS: [(&str, Rounding); 5] = [
    ("ROUND", Rounding::HalfAwayFromZero),
    ("FLOOR", Rounding::Down),
    ("CEIL", Rounding::Up),
    ("CEILING", Rounding::Up),
    ("TRUNC", Rounding::TowardZero),
];

/// Each third argument of `ROUND`, which must be in capitals.
const HALVES: [(&str, Rounding); 2] = [
    ("ROUND_HALF_EVEN", Rounding::HalfToEven),
    ("ROUND_HALF_AWAY_FROM_ZERO", Rounding::HalfAwayFromZero),
];

/// `ROUND` with a third argument says how it treats halves. A BIGNUMERIC loses its decimals before its halves are rounded to even before the point. An answer outside the type does `past`, where there can be one. A whole number becomes floating point first.
pub(crate) fn round(
    call: &Function,
    columns: &[TypedColumn],
    past: PastRounding,
) -> Result<(Node, Kind), Unread> {
    let (_, rounding) = FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))
        .ok_or(Unread::Unsupported)?;
    let (value, digits, rounding) = match (call.args.as_slice(), rounding) {
        ([value], _) => (value, 0, rounding),
        ([value, digits], Rounding::HalfAwayFromZero | Rounding::TowardZero) => {
            (value, digits_of(digits)?, rounding)
        }
        ([value, digits, Expression::Literal(mode)], Rounding::HalfAwayFromZero) => {
            (value, digits_of(digits)?, halves(mode)?)
        }
        _ => return Err(Unread::Unsupported),
    };
    let (node, kind) = match typed(value, columns)? {
        (node, kind @ Kind::Whole(_)) => (
            to_float(node, kind, FloatWidth::Double)?,
            Kind::Float(FloatWidth::Double),
        ),
        other => other,
    };
    let decimal = match kind {
        Kind::Decimal(decimal) => decimal,
        Kind::Float(width) if digits == 0 && matches!(call.args.as_slice(), [_] | [_, _]) => {
            return float_round(node, width, rounding);
        }
        Kind::Float(width) if digits < 0 && matches!(call.args.as_slice(), [_, _]) => {
            return float_round_tens(node, width, digits, rounding);
        }
        Kind::Float(width)
            if rounding == Rounding::HalfAwayFromZero && matches!(call.args.as_slice(), [_, _]) =>
        {
            return float_round_decimals(node, width, digits);
        }
        _ => return Err(Unread::UnsupportedTypes),
    };
    let exact = exact_rounded(decimal, digits, rounding).ok_or(Unread::Unsupported)?;
    let result = if is_numeric(decimal) {
        NUMERIC
    } else {
        BIGNUMERIC
    };
    let whole = |kind: DecimalType| kind.precision.saturating_sub(kind.scale);
    let past = if whole(exact) > whole(result) {
        past
    } else {
        PastRounding::Error
    };
    let step = |value: DecimalType, digits: i8, rounding: Rounding, node: Node| Node::Operation {
        operation: Operation::Round {
            value,
            digits,
            rounding,
            result,
            past,
        },
        operands: vec![node],
    };
    let node = if rounding == Rounding::HalfToEven && digits < 0 && !is_numeric(decimal) {
        let whole = step(decimal, 0, Rounding::TowardZero, node);
        step(result, digits, rounding, whole)
    } else {
        step(decimal, digits, rounding, node)
    };
    Ok((node, Kind::Decimal(result)))
}

fn halves(mode: &Literal) -> Result<Rounding, Unread> {
    let Literal::String(written) = mode else {
        return Err(Unread::Unsupported);
    };
    HALVES
        .into_iter()
        .find(|(name, _)| written == name)
        .map(|(_, rounding)| rounding)
        .ok_or(Unread::Unsupported)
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

/// Whether `call` is `name(...)` with nothing but arguments in it.
pub(crate) fn is_plain(call: &Function, name: &str) -> bool {
    call.name.eq_ignore_ascii_case(name)
        && call.qualified_name.is_empty()
        && call.name_clause.is_none()
        && call.on_error.is_none()
        && call.set_quantifier == SetQuantifier::None
        && !call.use_bracket_syntax
        && !call.no_parens
        && !call.quoted
        && !call.export_state
        && !call.from_separator
}

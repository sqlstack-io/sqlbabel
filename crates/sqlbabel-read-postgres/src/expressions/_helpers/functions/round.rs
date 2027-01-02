//! Rounding functions on a decimal, a whole number or a floating-point one.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::{Function, SetQuantifier};
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::main::exact::exact_rounded::exact_rounded;
use sqlbabel_tree::operations::models::{
    DecimalType, FloatWidth, Operation, PastRounding, Rounding,
};
use sqlbabel_tree::tree::models::{Node, TypedColumn, Unread};

use crate::expressions::_helpers::numbers::float::{float_round, to_float};
use crate::expressions::_helpers::numbers::whole::whole_as_decimal;
use crate::expressions::_helpers::operators::divide::rounded_quotient;
use crate::expressions::_helpers::reading::typed::typed;
use crate::expressions::models::Kind;

/// The most digits a rounding is read with.
const MOST_DIGITS: i8 = 38;
/// Each function and how it rounds.
const FUNCTIONS: [(&str, Rounding); 5] = [
    ("round", Rounding::HalfAwayFromZero),
    ("floor", Rounding::Down),
    ("ceil", Rounding::Up),
    ("ceiling", Rounding::Up),
    ("trunc", Rounding::TowardZero),
];

/// `floor` and `ceil` take no digits, and nothing rounds halves to even. A whole number becomes numeric beside digits. Without them it becomes floating point.
pub(crate) fn round(call: &Function, columns: &[TypedColumn]) -> Result<(Node, Kind), Unread> {
    let (_, rounding) = FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))
        .ok_or(Unread::Unsupported)?;
    let (value, digits) = match (call.args.as_slice(), rounding) {
        ([value], _) => (value, 0),
        ([value, digits], Rounding::HalfAwayFromZero | Rounding::TowardZero) => {
            (value, digits_of(digits)?)
        }
        _ => return Err(Unread::Unsupported),
    };
    let (node, kind) = typed(value, columns)?;
    let (node, decimal) = match kind {
        Kind::Other => {
            return rounded_quotient(&node, digits, rounding)
                .map(|(node, result)| (node, Kind::Decimal(result)))
                .ok_or(Unread::UnsupportedTypes);
        }
        Kind::Decimal(decimal) => (node, decimal),
        Kind::Whole(whole) if call.args.len() > 1 => whole_as_decimal(node, whole)?,
        Kind::Float(width) if call.args.len() == 1 => return float_round(node, width, rounding),
        Kind::Whole(_) => {
            let node = to_float(node, kind, FloatWidth::Double)?;
            return float_round(node, FloatWidth::Double, rounding);
        }
        _ => return Err(Unread::UnsupportedTypes),
    };
    let exact = exact_rounded(decimal, digits, rounding).ok_or(Unread::Unsupported)?;
    let result = answer_type(exact, digits)?;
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

/// Every digit the answer needs. Digits asked for past the value's own are written as zeros.
fn answer_type(exact: DecimalType, digits: i8) -> Result<DecimalType, Unread> {
    let zeros = u8::try_from(digits)
        .unwrap_or(0)
        .saturating_sub(exact.scale);
    let precision = exact
        .precision
        .checked_add(zeros)
        .ok_or(Unread::UnsupportedTypes)?;
    Ok(DecimalType {
        precision,
        scale: exact.scale.saturating_add(zeros),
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

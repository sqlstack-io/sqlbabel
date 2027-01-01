//! `/` between two numbers.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::main::exact::quotient_once::quotient_once;
use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::_helpers::numbers::float::{float_divide, is_float};
use crate::expressions::_helpers::numbers::whole::{beside_decimal, whole_sides};
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::_helpers::operators::whole_divide::{Asked, whole_divide};
use crate::expressions::models::Kind;

/// The digits of a quotient that are always right.
const SURE_DIGITS: u8 = 16;
/// The most digits of a decimal on most warehouses.
const MAX_PRECISION: u8 = 38;

pub(crate) fn divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    if is_float(left_kind, right_kind) {
        return float_divide((left, left_kind), (right, right_kind), on_zero);
    }
    if whole_sides(left_kind, right_kind).is_some() {
        return whole_divide(
            Asked::WholeDivide,
            (left, left_kind),
            (right, right_kind),
            on_zero,
        );
    }
    let other = left_kind;
    let (left, left_kind) = beside_decimal((left, left_kind), right_kind)?;
    let (right, right_kind) = beside_decimal((right, right_kind), other)?;
    let (Some(dividend), Some(divisor)) = (
        decimal(left_kind, right_kind),
        decimal(right_kind, left_kind),
    ) else {
        return Err(Unread::UnsupportedTypes);
    };
    let node = between(
        Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::NumericQuotientScale,
            rounding: Rounding::HalfAwayFromZero,
            on_zero,
        },
        left,
        right,
    );
    Ok((node, Kind::Other))
}

/// The type `kind` is divided as beside `other`. A whole number has as many digits as it needs, but two of them do not make an exact divide.
pub(crate) fn decimal(kind: Kind, other: Kind) -> Option<DecimalType> {
    match (kind, other) {
        (Kind::Decimal(kind), _) => Some(kind),
        (Kind::WholeNumber(digits, _), Kind::Decimal(_)) => Some(DecimalType {
            precision: digits,
            scale: 0,
        }),
        _ => None,
    }
}

/// A divide in `node` rounded to `digits`, and its type. Where the dividend has at most 16 digits once its point is moved by the divisor's decimals and `digits`, PostgreSQL's own quotient reaches no half and no whole number that the exact one does not, so it is one exact rounding. Past that both of PostgreSQL's roundings are kept. Digits below zero are not read, as they give no more room. `None` for any other node.
pub(crate) fn rounded_quotient(
    node: &Node,
    digits: i8,
    rounding: Rounding,
) -> Option<(Node, DecimalType)> {
    let Node::Operation {
        operation: divide,
        operands,
    } = node
    else {
        return None;
    };
    let Ok(digits) = u8::try_from(digits) else {
        return None;
    };
    let (steps, result) = quotient_once(*divide, digits, rounding)?;
    let is_exact = result.precision <= MAX_PRECISION && is_sure(*divide, digits);
    let (steps, operands) = if is_exact {
        (steps, operands.clone())
    } else {
        let twice = Operation::RoundQuotient {
            digits,
            rounding,
            result,
        };
        (vec![twice], vec![node.clone()])
    };
    steps
        .into_iter()
        .fold(operands, |operands, operation| {
            vec![Node::Operation {
                operation,
                operands,
            }]
        })
        .pop()
        .map(|node| (node, result))
}

/// Whether PostgreSQL's quotient has every digit that rounding it to `digits` depends on.
fn is_sure(divide: Operation, digits: u8) -> bool {
    let Operation::ExactDivide {
        dividend, divisor, ..
    } = divide
    else {
        return false;
    };
    divisor
        .scale
        .checked_add(digits)
        .and_then(|moved| {
            dividend
                .precision
                .checked_add(moved.saturating_sub(dividend.scale))
        })
        .is_some_and(|needed| needed <= SURE_DIGITS)
}

/// What is divided by, and what a zero there does: NULL when `divisor` is `NULLIF(value, 0)`, else `own`. A number written in the query is not looked for there, as NULLIF can change its type.
pub(crate) fn divisor(divisor: &Expression, own: OnZero) -> (&Expression, OnZero) {
    match divisor {
        Expression::Paren(inner) => self::divisor(&inner.this, own),
        Expression::Function(call) if is_plain(call, "nullif") => match call.args.as_slice() {
            [value, Expression::Literal(zero)]
                if matches!(&**zero, Literal::Number(text) if text == "0")
                    && !is_written(value) =>
            {
                (value, OnZero::Null)
            }
            _ => (divisor, own),
        },
        _ => (divisor, own),
    }
}

fn is_written(value: &Expression) -> bool {
    match value {
        Expression::Paren(inner) => is_written(&inner.this),
        Expression::Neg(inner) | Expression::Pos(inner) => is_written(&inner.this),
        Expression::Literal(_) => true,
        _ => false,
    }
}

//! `/` between two numbers.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_divide, is_float};
use crate::expressions::_helpers::numbers::whole::beside_decimal;
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;
/// The fewest decimals a divide keeps.
const MIN_SCALE: u8 = 6;
/// Each function that divides its two arguments, and what it does on zero.
const FUNCTIONS: [(&str, OnZero); 1] = [("try_divide", OnZero::NullOrTooLarge)];

/// Databricks compares a DECIMAL(38,38) with 0 in fewer decimals, so there it takes the smallest numbers for zero. A divide that is safe on zero is not read with such a divisor.
pub(crate) fn divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    if on_zero != OnZero::Error
        && matches!(right_kind, Kind::Decimal(divisor) if divisor.scale == MAX_PRECISION)
    {
        return Err(Unread::UnsupportedTypes);
    }
    if is_float(None, left_kind, right_kind) {
        return float_divide((left, left_kind), (right, right_kind), on_zero);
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
    let result = quotient(dividend, divisor);
    let node = between(
        Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            rounding: Rounding::HalfAwayFromZero,
            on_zero,
        },
        left,
        right,
    );
    Ok((node, Kind::Decimal(result)))
}

fn quotient(dividend: DecimalType, divisor: DecimalType) -> DecimalType {
    let whole = dividend
        .precision
        .saturating_sub(dividend.scale)
        .saturating_add(divisor.scale);
    let scale = dividend
        .scale
        .saturating_add(divisor.precision)
        .saturating_add(1)
        .max(MIN_SCALE);
    if whole.saturating_add(scale) <= MAX_PRECISION {
        DecimalType {
            precision: whole.saturating_add(scale),
            scale,
        }
    } else {
        DecimalType {
            precision: MAX_PRECISION,
            scale: MAX_PRECISION.saturating_sub(whole).max(MIN_SCALE),
        }
    }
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

/// What `call` does on zero, when it is one of those functions.
pub(crate) fn safe_function(call: &Function) -> Option<OnZero> {
    FUNCTIONS
        .into_iter()
        .find(|(name, _)| is_plain(call, name))
        .map(|(_, on_zero)| on_zero)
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

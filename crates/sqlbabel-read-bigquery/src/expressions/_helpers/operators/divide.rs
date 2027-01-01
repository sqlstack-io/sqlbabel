//! `/` between two numbers.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{
    DecimalType, DivideResult, OnZero, Operation, PastFloat, Rounding,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::functions::round::is_plain;
use crate::expressions::_helpers::numbers::float::{float_divide, is_float};
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// Digits a NUMERIC holds before the point.
const NUMERIC_WHOLE: u8 = 29;
/// What a NUMERIC answers in.
pub(crate) const NUMERIC: DecimalType = DecimalType {
    precision: 38,
    scale: 9,
};
/// Each function that divides its two arguments, and what it does on zero.
const FUNCTIONS: [(&str, OnZero); 1] = [("SAFE_DIVIDE", OnZero::NullOrTooLarge)];

pub(crate) fn divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    if is_float(None, left_kind, right_kind) {
        let past = if on_zero == OnZero::NullOrTooLarge {
            PastFloat::NullOrZero
        } else {
            PastFloat::ErrorOrZero
        };
        return float_divide((left, left_kind), (right, right_kind), on_zero, past);
    }
    let (Some(dividend), Some(divisor)) = (
        decimal(left_kind, right_kind),
        decimal(right_kind, left_kind),
    ) else {
        return Err(Unread::UnsupportedTypes);
    };
    if !is_numeric(dividend) || !is_numeric(divisor) {
        return Err(Unread::UnsupportedTypes);
    }
    let result = NUMERIC;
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

/// Whether `kind` is a NUMERIC. A BIGNUMERIC, which divides by another rule, must be given with its full 38 decimals whatever its declared size.
pub(crate) fn is_numeric(kind: DecimalType) -> bool {
    kind.scale <= NUMERIC.scale && kind.precision.saturating_sub(kind.scale) <= NUMERIC_WHOLE
}

/// The type `kind` is divided as beside `other`. A whole number has as many digits as it needs, but only a NUMERIC beside a number written in the query makes the divide exact.
pub(crate) fn decimal(kind: Kind, other: Kind) -> Option<DecimalType> {
    match (kind, other) {
        (Kind::Decimal(kind), _) => Some(kind),
        (Kind::DecimalNumber(kind), Kind::Decimal(_)) => Some(kind),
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

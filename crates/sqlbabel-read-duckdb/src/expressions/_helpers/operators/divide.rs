//! `decimal_division` of two numbers.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::whole::as_decimal;
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::_helpers::reading::typed::is_plain;
use crate::expressions::models::Kind;

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;
/// The fewest decimals an answer keeps when the call does not say.
const MIN_SCALE: u8 = 6;

/// The answer keeps `decimals` decimals, or DuckDB's own choice when the call does not say.
pub(crate) fn divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    decimals: Option<u8>,
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    if [left_kind, right_kind]
        .iter()
        .any(|kind| matches!(kind, Kind::Whole(_)))
    {
        return Err(Unread::UnsupportedTypes);
    }
    let (left, dividend) = as_decimal((left, left_kind))?;
    let (right, divisor) = as_decimal((right, right_kind))?;
    let scale = decimals.unwrap_or_else(|| {
        dividend
            .scale
            .saturating_add(divisor.precision)
            .saturating_add(1)
            .max(MIN_SCALE)
    });
    let precision = dividend
        .precision
        .saturating_sub(dividend.scale)
        .saturating_add(divisor.scale)
        .saturating_add(scale);
    if precision > MAX_PRECISION {
        return Err(Unread::UnsupportedTypes);
    }
    let result = DecimalType { precision, scale };
    let node = between(
        Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            rounding: Rounding::HalfToEven,
            on_zero,
        },
        left,
        right,
    );
    Ok((node, Kind::Decimal(result)))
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

//! `/` between two numbers.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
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

/// The divide in `node` with decimals that do not depend on its values, when rounding it to `digits` gives what rounding PostgreSQL's own quotient does. Halves away from zero and toward zero, the divide is rounded that way itself. Down and up, it keeps enough decimals for a quotient beside a whole number to stay beside it. Only where the dividend has at most 16 digits once its point is moved by the divisor's decimals and `digits`: past that, PostgreSQL's quotient could reach a half or a whole number. Digits below zero are not read, as they give no more room. `None` for any other node.
pub(crate) fn quotient_to_round(
    node: &Node,
    digits: i8,
    rounding: Rounding,
) -> Option<(Node, DecimalType)> {
    let Node::Operation {
        operation:
            Operation::ExactDivide {
                dividend,
                divisor,
                result: DivideResult::NumericQuotientScale,
                on_zero,
                ..
            },
        operands,
    } = node
    else {
        return None;
    };
    let Ok(digits) = u8::try_from(digits) else {
        return None;
    };
    let moved = divisor
        .scale
        .checked_add(digits)?
        .saturating_sub(dividend.scale);
    let needed = dividend.precision.checked_add(moved)?;
    if needed > SURE_DIGITS {
        return None;
    }
    let (scale, rounding) = match rounding {
        Rounding::Down | Rounding::Up => {
            let more = dividend.scale.saturating_sub(divisor.scale);
            (
                divisor.precision.checked_add(more)?,
                Rounding::HalfAwayFromZero,
            )
        }
        _ => (digits, rounding),
    };
    let whole = dividend.precision.checked_sub(dividend.scale)?;
    let precision = [divisor.scale, scale, 1]
        .into_iter()
        .try_fold(whole, u8::checked_add)?;
    let result = DecimalType { precision, scale };
    let node = Node::Operation {
        operation: Operation::ExactDivide {
            dividend: *dividend,
            divisor: *divisor,
            result: DivideResult::Fixed(result),
            rounding,
            on_zero: *on_zero,
        },
        operands: operands.clone(),
    };
    (precision <= MAX_PRECISION).then_some((node, result))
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

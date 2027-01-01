//! `/` between two numbers.

use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::float::{float_operation, is_float};
use crate::expressions::_helpers::hidden::between;
use crate::expressions::models::Kind;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;
/// The fewest decimals a divide keeps.
const MIN_SCALE: u8 = 6;

/// Databricks compares a DECIMAL(38,38) with 0 in fewer decimals, so there it takes the smallest numbers for zero. A divide that is safe on zero is not read with such a divisor.
pub(crate) fn divide(
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    on_zero: OnZero,
) -> Result<(Node, Kind), Unread> {
    if is_float(None, left_kind, right_kind) && on_zero == OnZero::Error {
        return float_operation(None, (left, left_kind), (right, right_kind));
    }
    let (Some(dividend), Some(divisor)) = (
        decimal(left_kind, right_kind),
        decimal(right_kind, left_kind),
    ) else {
        return Err(Unread::UnsupportedTypes);
    };
    if on_zero != OnZero::Error && divisor.scale == MAX_PRECISION {
        return Err(Unread::UnsupportedTypes);
    }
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

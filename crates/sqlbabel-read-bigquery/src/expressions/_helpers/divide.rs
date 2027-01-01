//! `/` between two numbers.

use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::float::{float_operation, is_float};
use crate::expressions::_helpers::hidden::between;
use crate::expressions::models::Kind;

/// Digits a NUMERIC holds before the point.
const NUMERIC_WHOLE: u8 = 29;
/// What a NUMERIC answers in.
pub(crate) const NUMERIC: DecimalType = DecimalType {
    precision: 38,
    scale: 9,
};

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

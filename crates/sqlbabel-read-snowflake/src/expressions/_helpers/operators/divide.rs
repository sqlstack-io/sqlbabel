//! `/` between two numbers.

use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{ColumnType, Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_operation, is_float};
use crate::expressions::_helpers::operators::hidden::between;

/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;
/// Decimals a divide adds to the dividend's.
const ADDED_SCALE: u8 = 6;
/// Decimals past which a divide adds none.
const ADDED_SCALE_LIMIT: u8 = 12;

pub(crate) fn divide(
    (left, left_kind): (Node, ColumnType),
    (right, right_kind): (Node, ColumnType),
    on_zero: OnZero,
) -> Result<(Node, ColumnType), Unread> {
    if is_float(left_kind, right_kind) && on_zero == OnZero::Error {
        return float_operation(None, (left, left_kind), (right, right_kind));
    }
    let (ColumnType::Decimal(dividend), ColumnType::Decimal(divisor)) = (left_kind, right_kind)
    else {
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
    Ok((node, ColumnType::Decimal(result)))
}

fn quotient(dividend: DecimalType, divisor: DecimalType) -> DecimalType {
    let scale = dividend
        .scale
        .saturating_add(ADDED_SCALE)
        .min(ADDED_SCALE_LIMIT)
        .max(dividend.scale);
    let whole = dividend
        .precision
        .saturating_sub(dividend.scale)
        .saturating_add(divisor.scale);
    DecimalType {
        precision: whole.saturating_add(scale).min(MAX_PRECISION),
        scale,
    }
}

//! `decimal_division` of two numbers.

use sqlbabel_tree::operations::models::{DecimalType, DivideResult, OnZero, Operation, Rounding};
use sqlbabel_tree::tree::models::{ColumnType, Node, Unread};

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;
/// The fewest decimals an answer keeps when the call does not say.
const MIN_SCALE: u8 = 6;

/// The answer keeps `decimals` decimals, or DuckDB's own choice when the call does not say.
pub(crate) fn divide(
    (left, left_kind): (Node, ColumnType),
    (right, right_kind): (Node, ColumnType),
    decimals: Option<u8>,
) -> Result<(Node, ColumnType), Unread> {
    let (ColumnType::Decimal(dividend), ColumnType::Decimal(divisor)) = (left_kind, right_kind)
    else {
        return Err(Unread::UnsupportedTypes);
    };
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
    let node = Node::Operation {
        operation: Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            rounding: Rounding::HalfToEven,
            on_zero: OnZero::Error,
        },
        operands: vec![left, right],
    };
    Ok((node, ColumnType::Decimal(result)))
}

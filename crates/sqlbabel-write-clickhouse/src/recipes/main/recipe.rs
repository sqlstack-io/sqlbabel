//! `recipe`: ClickHouse's SQL for each operation.

use sqlbabel_tree::operations::models::{OnZero, Operation};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::exact_divide::exact_divide;

/// ClickHouse's SQL for `operation`, or `None` when it is not written yet.
pub fn recipe(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::ExactDivide {
            dividend,
            divisor,
            result,
            rounding,
            on_zero: OnZero::Error,
        } => exact_divide(dividend, divisor, result, rounding),
        Operation::ExactDivide { .. } => None,
    }
}

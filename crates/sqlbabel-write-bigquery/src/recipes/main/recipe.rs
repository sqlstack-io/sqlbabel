//! `recipe`: BigQuery's SQL for each operation.

use sqlbabel_tree::operations::models::{DivideResult, OnZero, Operation, Steps};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::arithmetic::arithmetic;
use crate::recipes::_helpers::exact_divide::{exact_divide, fits_bignumeric};
use crate::recipes::_helpers::long_divide::long_divide;

/// BigQuery's SQL for `operation`, or `None` when it is not written yet.
pub fn recipe(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            rounding,
            on_zero: OnZero::Error,
        } if fits_bignumeric(result) => exact_divide(dividend, divisor, result, rounding)
            .or_else(|| long_divide(divisor, result, rounding)),
        Operation::Arithmetic {
            operator,
            left,
            right,
            result,
            steps: Steps::Exact,
        } => arithmetic(operator, left, right, result),
        Operation::Negate(_) => Some(vec![Piece::Sql("-"), Piece::Operand(0)]),
        Operation::ExactDivide { .. } | Operation::Arithmetic { .. } => None,
    }
}

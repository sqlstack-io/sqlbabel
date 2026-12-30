//! `recipe`: ClickHouse's SQL for each operation.

use sqlbabel_tree::operations::models::{DivideResult, OnZero, Operation, Rounding, Steps};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::arithmetic::{arithmetic, wrapping_arithmetic};
use crate::recipes::_helpers::exact_divide::{exact_divide, own_divide};

/// ClickHouse's SQL for `operation`, or `None` when it is not written yet.
pub fn recipe(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            rounding,
            on_zero: OnZero::Error,
        } => exact_divide(dividend, divisor, result, rounding),
        Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            rounding: Rounding::TowardZero,
            on_zero: OnZero::ErrorEvenIfDividendNull,
        } => own_divide(dividend, divisor, result),
        Operation::Arithmetic {
            operator,
            left,
            right,
            result,
            steps: Steps::Exact,
        } => arithmetic(operator, left, right, result),
        Operation::Arithmetic {
            operator,
            left,
            right,
            result,
            steps: Steps::Signed128,
        } => wrapping_arithmetic(operator, left, right, result),
        Operation::Negate(_) => Some(vec![Piece::Sql("-"), Piece::Operand(0)]),
        Operation::ExactDivide { .. } => None,
    }
}

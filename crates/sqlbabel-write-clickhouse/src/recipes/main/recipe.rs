//! `recipe`: ClickHouse's SQL for each operation.

use sqlbabel_tree::operations::main::filled::filled;
use sqlbabel_tree::operations::main::safe_divide::safe_divide;
use sqlbabel_tree::operations::models::{
    DivideResult, OnZero, Operation, PastRounding, PastType, Rounding, Steps,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::arithmetic::{arithmetic, wrapping_arithmetic};
use crate::recipes::_helpers::exact_divide::{exact_divide, own_divide, zero};
use crate::recipes::_helpers::float::{float_arithmetic, float_divide, to_float};
use crate::recipes::_helpers::float_round::float_round;
use crate::recipes::_helpers::round::{round, rounded};
use crate::recipes::_helpers::sign::sign;
use crate::recipes::_helpers::whole::{
    own_operator, whole_absolute, whole_arithmetic, whole_negate, whole_round, whole_to_decimal,
};
use crate::recipes::_helpers::whole_divide::{remainder, whole_divide};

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
        Operation::Round {
            value,
            digits,
            rounding,
            result,
        } => round(value, digits, rounding, result),
        Operation::Negate {
            past: PastType::Error,
            ..
        } => Some(vec![Piece::Sql("0 - "), Piece::Operand(0)]),
        Operation::Negate {
            past: PastType::Wraps,
            ..
        }
        | Operation::FloatNegate(_) => Some(vec![Piece::Sql("-"), Piece::Operand(0)]),
        Operation::Absolute {
            past: PastType::Error,
            ..
        } => Some(filled("abs(0 - #)")),
        Operation::Absolute {
            past: PastType::Wraps,
            ..
        }
        | Operation::FloatAbsolute(_) => Some(filled("abs(#)")),
        Operation::WholeAbsolute { value, result } => whole_absolute(value, result),
        Operation::Sign { .. } | Operation::FloatSign { .. } => sign(operation),
        Operation::FloatArithmetic {
            operator,
            width,
            past,
        } => float_arithmetic(operator, width, past),
        Operation::FloatDivide {
            width,
            on_zero,
            past,
        } => float_divide(width, on_zero, past),
        Operation::FloatRound {
            width,
            rounding,
            zero,
        } => float_round(width, rounding, zero),
        Operation::ToFloat { value, width, rule } => to_float(value, width, rule),
        Operation::WholeArithmetic {
            operator,
            left,
            right,
            result,
            past: PastType::Error,
        } => whole_arithmetic(operator, left, right, result),
        Operation::WholeNegate {
            value,
            result,
            past: PastType::Error,
        } => whole_negate(value, result),
        Operation::WholeArithmetic {
            operator,
            past: PastType::Wraps,
            ..
        } => Some(own_operator(operator)),
        Operation::WholeNegate {
            past: PastType::Wraps,
            ..
        } => Some(vec![Piece::Sql("-"), Piece::Operand(0)]),
        Operation::WholeRound {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Error,
        } => whole_round(value, digits, rounding, result),
        Operation::WholeRound {
            digits,
            rounding,
            past: PastRounding::Wraps | PastRounding::MultipleBelow,
            ..
        } => Some(rounded(vec![Piece::Operand(0)], digits, rounding)),
        Operation::WholeToDecimal { value, result } => Some(whole_to_decimal(value, result)),
        Operation::WholeDivide {
            dividend,
            divisor,
            result,
            on_zero: on_zero @ (OnZero::Error | OnZero::ErrorEvenIfDividendNull),
        } => whole_divide(dividend, divisor, result, on_zero != OnZero::Error),
        Operation::Remainder {
            dividend,
            divisor,
            result,
            sign,
            on_zero: on_zero @ (OnZero::Error | OnZero::ErrorEvenIfDividendNull),
        } => remainder(dividend, divisor, result, sign, on_zero != OnZero::Error),
        Operation::ExactDivide {
            on_zero: OnZero::Null | OnZero::Zero | OnZero::ZeroEvenIfDivisorNull,
            ..
        }
        | Operation::WholeDivide {
            on_zero: OnZero::Null,
            ..
        }
        | Operation::Remainder {
            on_zero: OnZero::Null,
            ..
        } => safe_divide(operation, recipe, zero),
        Operation::ExactDivide { .. }
        | Operation::WholeDivide { .. }
        | Operation::Remainder { .. }
        | Operation::MayHideDivideByZero(_) => None,
    }
}

//! `recipe`: BigQuery's SQL for each operation.

use sqlbabel_tree::operations::main::filled::filled;
use sqlbabel_tree::operations::main::safe_divide::safe_divide;
use sqlbabel_tree::operations::models::{
    BelowZero, DivideResult, OnZero, Operation, PastRounding, PastType, Steps,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::extreme::extreme;
use crate::recipes::_helpers::functions::float_round::float_round;
use crate::recipes::_helpers::functions::power::power;
use crate::recipes::_helpers::functions::round::round;
use crate::recipes::_helpers::functions::sign::sign;
use crate::recipes::_helpers::numbers::float::{float_arithmetic, float_divide, to_float};
use crate::recipes::_helpers::numbers::whole::{
    whole_absolute, whole_arithmetic, whole_negate, whole_round, whole_to_decimal,
};
use crate::recipes::_helpers::operators::arithmetic::arithmetic;
use crate::recipes::_helpers::operators::exact_divide::{exact_divide, fits_bignumeric, zero};
use crate::recipes::_helpers::operators::long_divide::long_divide;
use crate::recipes::_helpers::operators::whole_divide::cut;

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
        Operation::Round {
            value,
            digits,
            rounding,
            result,
        } if fits_bignumeric(result) && fits_bignumeric(value) => {
            round(value, digits, rounding, result)
        }
        Operation::Negate {
            past: PastType::Error,
            ..
        }
        | Operation::FloatNegate(_) => Some(vec![Piece::Sql("-"), Piece::Operand(0)]),
        Operation::Absolute {
            past: PastType::Error,
            ..
        }
        | Operation::FloatAbsolute(_) => Some(filled("ABS(#)")),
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
        Operation::Power(rules) => power(rules),
        Operation::SquareRoot(BelowZero::Error) => Some(filled("SQRT(#)")),
        Operation::SquareRoot(BelowZero::Nan) => {
            Some(filled("IF(# < 0, CAST('NaN' AS FLOAT64), SQRT(#))"))
        }
        Operation::Extreme { .. } => extreme(operation),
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
        Operation::WholeRound {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Error,
        } => whole_round(value, digits, rounding, result),
        Operation::WholeToDecimal { value, result } => whole_to_decimal(value, result),
        Operation::WholeDivide {
            on_zero: OnZero::Error,
            ..
        }
        | Operation::Remainder {
            on_zero: OnZero::Error,
            ..
        } => cut(operation),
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
        | Operation::Arithmetic { .. }
        | Operation::Round { .. }
        | Operation::WholeArithmetic { .. }
        | Operation::Negate { .. }
        | Operation::Absolute { .. }
        | Operation::WholeNegate { .. }
        | Operation::WholeRound { .. }
        | Operation::MayHideFailure(_) => None,
    }
}

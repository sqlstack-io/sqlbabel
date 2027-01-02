//! `recipe`: Databricks's SQL for each operation.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::safe_divide::safe_divide;
use sqlbabel_tree::operations::models::{
    FloatOnZero, OnZero, Operation, PastFloat, PastRounding, PastType, RemainderFails,
    SeededFunction, Steps,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::extreme::extreme;
use crate::recipes::_helpers::functions::float_function::float_function;
use crate::recipes::_helpers::functions::round::round;
use crate::recipes::_helpers::functions::sign::sign;
use crate::recipes::_helpers::functions::whole_function::whole_function;
use crate::recipes::_helpers::numbers::float::{float_arithmetic, float_divide, to_float};
use crate::recipes::_helpers::numbers::safe::safe_decimals;
use crate::recipes::_helpers::numbers::whole::{
    whole_arithmetic, whole_negate, whole_round, whole_to_decimal,
};
use crate::recipes::_helpers::operators::arithmetic::arithmetic;
use crate::recipes::_helpers::operators::exact_divide::{LONG, divide, zero};
use crate::recipes::_helpers::operators::whole_divide::{remainder, whole_divide};

/// Databricks's SQL for `operation`, or `None` when it is not written yet.
pub fn recipe(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::SeededRandom(SeededFunction::DatabricksRand) => Some(filled("rand(#)")),
        Operation::SeededRandom(SeededFunction::DatabricksRandom) => Some(filled("random(#)")),
        Operation::SeededRandom(SeededFunction::DatabricksRandn) => Some(filled("randn(#)")),
        Operation::ExactDivide {
            on_zero: OnZero::Error | OnZero::NullOrTooLarge,
            ..
        } => divide(operation),
        Operation::Arithmetic {
            operator,
            left,
            right,
            result,
            steps: Steps::Exact | Steps::HeldIn128,
        } => arithmetic(operator, left, right, result),
        Operation::Arithmetic {
            operator,
            left,
            right,
            result,
            steps: Steps::ExactOrNull,
        } => safe_decimals(operator, left, right, result),
        Operation::Round {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Error,
        } => round(value, digits, rounding, result),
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
        Operation::WholeAbsolute { .. }
        | Operation::Bucket { .. }
        | Operation::WholePower { .. }
        | Operation::CountBits { .. }
        | Operation::WholeDigits { .. }
        | Operation::WholeReplace { .. }
        | Operation::ToWhole { .. }
        | Operation::ToDecimal { .. }
        | Operation::WholeWithin(_)
        | Operation::Common { .. }
        | Operation::WholeArithmetic {
            past: PastType::Null,
            ..
        }
        | Operation::WholeNegate {
            past: PastType::Null,
            ..
        } => whole_function(operation),
        Operation::Sign { .. } | Operation::FloatSign { .. } => sign(operation),
        Operation::FloatArithmetic { operator, past, .. } => float_arithmetic(operator, past),
        Operation::FloatDivide {
            on_zero: FloatOnZero::Null | FloatOnZero::Zero | FloatOnZero::ZeroEvenIfDivisorNull,
            past: PastFloat::InfinityOrZero | PastFloat::ErrorOrZero | PastFloat::Error,
            ..
        }
        | Operation::FloatRemainder {
            on_zero: FloatOnZero::Null,
            ..
        } => safe_divide(operation, recipe, zero, LONG),
        Operation::FloatDivide {
            width,
            on_zero,
            past,
        } => float_divide(width, on_zero, past),
        Operation::FloatRemainder { .. }
        | Operation::FloatCheck { .. }
        | Operation::TruthAsNumber(_)
        | Operation::FloatReplace { .. }
        | Operation::FloatRound { .. }
        | Operation::FloatRoundDecimals { .. }
        | Operation::FloatRoundTens { .. }
        | Operation::FloatToBigint { .. }
        | Operation::FloatToDecimal { .. }
        | Operation::Power(_)
        | Operation::Maths(_)
        | Operation::ListLength { .. }
        | Operation::ListProduct { .. }
        | Operation::SquareRoot(_) => float_function(operation),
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
            dividend,
            divisor,
            result,
            on_zero: OnZero::Error,
        } => whole_divide(dividend, divisor, result),
        Operation::Remainder {
            dividend,
            divisor,
            result,
            sign,
            on_zero: OnZero::Error,
            fails: RemainderFails::Never,
        } => remainder(dividend, divisor, result, sign),
        Operation::ExactDivide {
            on_zero: OnZero::Null | OnZero::Zero | OnZero::ZeroEvenIfDivisorNull,
            ..
        }
        | Operation::WholeDivide {
            on_zero: OnZero::Null | OnZero::Zero | OnZero::NullOrTooLarge | OnZero::ZeroOrTooLarge,
            ..
        }
        | Operation::Remainder {
            on_zero: OnZero::Null | OnZero::Zero,
            ..
        } => safe_divide(operation, recipe, zero, LONG),
        Operation::ExactDivide { .. }
        | Operation::WholeDivide { .. }
        | Operation::Remainder { .. }
        | Operation::Arithmetic { .. }
        | Operation::WholeArithmetic { .. }
        | Operation::Negate { .. }
        | Operation::Absolute { .. }
        | Operation::WholeNegate { .. }
        | Operation::WholeRound { .. }
        | Operation::Round { .. }
        | Operation::RoundQuotient { .. }
        | Operation::DecimalRoot { .. }
        | Operation::DecimalPower { .. }
        | Operation::SeededRandom(_)
        | Operation::MayLoseZeroSign
        | Operation::MayHideFailure(_)
        | Operation::DecimalWithin { .. } => None,
    }
}

//! `recipe`: ClickHouse's SQL for each operation.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::safe_divide::safe_divide;
use sqlbabel_tree::operations::models::{
    DivideResult, FloatOnZero, OnZero, Operation, PastFloat, PastRounding, PastType, Rounding,
    Steps,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::extreme::extreme;
use crate::recipes::_helpers::functions::float_function::float_function;
use crate::recipes::_helpers::functions::round::{round, rounded};
use crate::recipes::_helpers::functions::sign::sign;
use crate::recipes::_helpers::functions::whole_function::whole_function;
use crate::recipes::_helpers::numbers::float::{float_arithmetic, float_divide, to_float};
use crate::recipes::_helpers::numbers::whole::whole;
use crate::recipes::_helpers::operators::arithmetic::{arithmetic, wrapping_arithmetic};
use crate::recipes::_helpers::operators::exact_divide::{LONG, exact_divide, own_divide, zero};
use crate::recipes::_helpers::operators::whole_divide::cut;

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
            steps: Steps::Exact | Steps::HeldIn128,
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
            past: PastRounding::Error,
        } => round(value, digits, rounding, result),
        Operation::Round {
            digits,
            rounding,
            past: PastRounding::Wraps,
            ..
        } => Some(rounded(vec![Piece::Operand(0)], digits, rounding)),
        Operation::Negate {
            past: PastType::Error,
            ..
        } => Some(filled("0 - #")),
        Operation::Negate {
            past: PastType::Wraps,
            ..
        }
        | Operation::FloatNegate(_) => Some(filled("-#")),
        Operation::Absolute {
            past: PastType::Error,
            ..
        } => Some(filled("abs(0 - #)")),
        Operation::Absolute {
            past: PastType::Wraps,
            ..
        }
        | Operation::FloatAbsolute(_) => Some(filled("abs(#)")),
        Operation::Bucket { .. }
        | Operation::WholePower { .. }
        | Operation::CountBits { .. }
        | Operation::Common { .. }
        | Operation::WholeDigits { .. }
        | Operation::WholeReplace { .. }
        | Operation::ToWhole { .. }
        | Operation::DecimalWithin { .. }
        | Operation::WholeWithin(_) => whole_function(operation),
        Operation::Sign { .. } | Operation::FloatSign { .. } => sign(operation),
        Operation::FloatArithmetic {
            operator,
            width,
            past,
        } => float_arithmetic(operator, width, past),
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
        Operation::WholeArithmetic { .. }
        | Operation::WholeNegate { .. }
        | Operation::WholeAbsolute { .. }
        | Operation::WholeRound { .. }
        | Operation::WholeToDecimal { .. }
        | Operation::ToDecimal { .. } => whole(operation),
        Operation::WholeDivide {
            on_zero: OnZero::Error | OnZero::ErrorEvenIfDividendNull,
            ..
        }
        | Operation::Remainder {
            on_zero: OnZero::Error | OnZero::ErrorEvenIfDividendNull,
            ..
        } => cut(operation),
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
        | Operation::Round { .. }
        | Operation::Negate { .. }
        | Operation::Absolute { .. }
        | Operation::Arithmetic {
            steps: Steps::ExactOrNull,
            ..
        }
        | Operation::RoundQuotient { .. }
        | Operation::DecimalRoot { .. }
        | Operation::DecimalPower { .. }
        | Operation::SeededRandom(_)
        | Operation::MayLoseZeroSign
        | Operation::MayHideFailure(_) => None,
    }
}

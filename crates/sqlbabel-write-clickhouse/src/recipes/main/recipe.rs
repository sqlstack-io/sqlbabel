//! `recipe`: ClickHouse's SQL for each operation.

use sqlbabel_tree::operations::main::filled::filled;
use sqlbabel_tree::operations::main::replaced_whole::replaced_whole;
use sqlbabel_tree::operations::main::safe_divide::safe_divide;
use sqlbabel_tree::operations::models::{
    DivideResult, OnZero, Operation, PastRounding, PastType, Rounding, Steps,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::count_bits::count_bits;
use crate::recipes::_helpers::functions::extreme::extreme;
use crate::recipes::_helpers::functions::float_function::float_function;
use crate::recipes::_helpers::functions::gcd_lcm::gcd_lcm;
use crate::recipes::_helpers::functions::round::{round, rounded};
use crate::recipes::_helpers::functions::sign::sign;
use crate::recipes::_helpers::functions::whole_digits::whole_digits;
use crate::recipes::_helpers::numbers::float::{float_arithmetic, float_divide, to_float};
use crate::recipes::_helpers::numbers::whole::whole;
use crate::recipes::_helpers::operators::arithmetic::{arithmetic, wrapping_arithmetic};
use crate::recipes::_helpers::operators::exact_divide::{exact_divide, own_divide, zero};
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
        Operation::CountBits {
            value,
            counted,
            result,
        } => count_bits(value, counted, result),
        Operation::Common { .. } => gcd_lcm(operation),
        Operation::WholeDigits { .. } => whole_digits(operation),
        Operation::WholeReplace { replaced, with, .. } => Some(replaced_whole(replaced, with)),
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
        Operation::FloatCheck { .. }
        | Operation::TruthAsNumber(_)
        | Operation::FloatReplace { .. }
        | Operation::FloatRound { .. }
        | Operation::Power(_)
        | Operation::Maths(_)
        | Operation::SquareRoot(_) => float_function(operation),
        Operation::Extreme { .. } => extreme(operation),
        Operation::ToFloat { value, width, rule } => to_float(value, width, rule),
        Operation::WholeArithmetic { .. }
        | Operation::WholeNegate { .. }
        | Operation::WholeAbsolute { .. }
        | Operation::WholeRound { .. }
        | Operation::WholeToDecimal { .. } => whole(operation),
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
        | Operation::Round { .. }
        | Operation::Negate { .. }
        | Operation::Absolute { .. }
        | Operation::Arithmetic {
            steps: Steps::ExactOrNull,
            ..
        }
        | Operation::MayHideFailure(_) => None,
    }
}

//! `float_function`: BigQuery's SQL for the functions and the remainder of floating-point numbers.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{BelowZero, Operation, Replaces};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::float_check::float_check;
use crate::recipes::_helpers::functions::float_round::float_round;
use crate::recipes::_helpers::functions::float_round_decimals::float_round_decimals;
use crate::recipes::_helpers::functions::float_round_tens::float_round_tens;
use crate::recipes::_helpers::functions::float_to_bigint::float_to_bigint;
use crate::recipes::_helpers::functions::float_to_decimal::float_to_decimal;
use crate::recipes::_helpers::functions::list_length::list_length;
use crate::recipes::_helpers::functions::maths::maths;
use crate::recipes::_helpers::functions::power::power;
use crate::recipes::_helpers::operators::float_remainder::float_remainder;

/// A check, a remainder, a replacement for NaN, rounding to a whole number or to decimals, a power, another maths function or a square root. `None` for any other operation.
pub(crate) fn float_function(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::FloatRemainder { rule, on_zero } => float_remainder(rule, on_zero),
        Operation::FloatRound {
            width,
            rounding,
            zero,
        } => float_round(width, rounding, zero),
        Operation::FloatRoundDecimals {
            width,
            decimals,
            rounding,
            rule,
            zero,
        } => float_round_decimals((width, rounding), decimals, rule, zero),
        Operation::FloatRoundTens {
            tens,
            rounding,
            rule,
            zero,
        } => float_round_tens(tens, rounding, rule, zero),
        Operation::FloatToBigint { rounding, ends } => float_to_bigint(rounding, ends),
        Operation::FloatToDecimal { result } => float_to_decimal(result),
        Operation::FloatCheck { .. } | Operation::TruthAsNumber(_) => float_check(operation),
        Operation::FloatReplace {
            replaces: Replaces::Nan,
            ..
        } => Some(filled("IF(IS_NAN(#), @, #)")),
        Operation::FloatReplace {
            replaces: Replaces::NotFiniteOrNull,
            ..
        } => Some(filled("IF(ABS(#) < CAST('inf' AS FLOAT64), #, @)")),
        Operation::Power(rules) => power(rules),
        Operation::Maths(rules) => maths(rules),
        Operation::ListLength { of, past, .. } => list_length(of, past),
        Operation::SquareRoot(BelowZero::Error) => Some(filled("SQRT(#)")),
        Operation::SquareRoot(BelowZero::Null) => Some(filled("SAFE.SQRT(#)")),
        Operation::SquareRoot(BelowZero::Nan) => {
            Some(filled("IF(# < 0, CAST('NaN' AS FLOAT64), SQRT(#))"))
        }
        _ => None,
    }
}

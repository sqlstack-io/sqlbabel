//! `float_function`: Databricks's SQL for the functions of floating-point numbers alone.

use sqlbabel_tree::operations::main::filled::filled;
use sqlbabel_tree::operations::models::{BelowZero, Operation};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::float_check::float_check;
use crate::recipes::_helpers::functions::float_round::float_round;
use crate::recipes::_helpers::functions::power::power;

/// A check, rounding to a whole number, a power or a square root. `None` for any other operation.
pub(crate) fn float_function(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::FloatRound {
            width,
            rounding,
            zero,
        } => float_round(width, rounding, zero),
        Operation::FloatCheck { .. } | Operation::TruthAsNumber(_) => float_check(operation),
        Operation::Power(rules) => power(rules),
        Operation::SquareRoot(BelowZero::Error) => Some(filled(
            "CASE WHEN # < 0 THEN CAST(RAISE_ERROR('square root of a negative number') AS DOUBLE) ELSE SQRT(#) END",
        )),
        Operation::SquareRoot(BelowZero::Nan) => Some(filled("SQRT(#)")),
        _ => None,
    }
}

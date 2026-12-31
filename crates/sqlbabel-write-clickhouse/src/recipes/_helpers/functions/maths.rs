//! `maths`: ClickHouse's SQL for maths functions whose last digits are not certain.

use sqlbabel_tree::operations::main::filled::filled;
use sqlbabel_tree::operations::models::{
    AtZero, MathsFunction, MathsRules, MinusOneAndBelow, PastFloat,
};
use sqlbabel_tree::writing::models::Piece;

/// Its own functions, or the rules of the others around them. `throwIf` holds the whole test, as in a divide. `None` for other limits than ClickHouse's.
pub(crate) fn maths(rules: MathsRules) -> Option<Vec<Piece>> {
    if rules.past != PastFloat::InfinityOrZero {
        return None;
    }
    Some(filled(match rules.function {
        MathsFunction::LongSide => {
            "hypot(#, @)"
        }
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Null) => {
            "CASE WHEN # <= -1 THEN NULL ELSE log1p(#) END"
        }
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Float) => {
            "log1p(#)"
        }
        MathsFunction::Secant => {
            "1 / COS(#)"
        }
        MathsFunction::Cosecant(AtZero::Error) => {
            "if(throwIf(# = 0, 'division by zero'), NULL, 1 / SIN(#))"
        }
        MathsFunction::Cosecant(AtZero::Infinity) => {
            "1 / SIN(#)"
        }
    }))
}

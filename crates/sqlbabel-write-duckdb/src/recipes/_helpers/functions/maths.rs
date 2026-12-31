//! `maths`: DuckDB's SQL for maths functions whose last digits are not certain.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    AtPole, AtZero, MathsFunction, MathsRules, MinusOneAndBelow, PastFloat,
};
use sqlbabel_tree::writing::models::Piece;

/// The larger side is taken out of `hypot` so that no square is too large. Dividing by what `1 + #` really came to makes up for the digits it lost. `None` for other limits than DuckDB's, and for the error function, which it does not have.
pub(crate) fn maths(rules: MathsRules) -> Option<Vec<Piece>> {
    if rules.past != PastFloat::InfinityOrZero {
        return None;
    }
    Some(filled(match rules.function {
        MathsFunction::LongSide => {
            "CASE WHEN ABS(#) = 'infinity'::DOUBLE AND @ IS NOT NULL OR ABS(@) = 'infinity'::DOUBLE AND # IS NOT NULL THEN 'infinity'::DOUBLE WHEN ABS(#) > ABS(@) THEN ABS(#) * SQRT(1 + (@ / #) * (@ / #)) WHEN @ = 0 THEN ABS(#) ELSE ABS(@) * SQRT(1 + (# / @) * (# / @)) END"
        }
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Null) => {
            "CASE WHEN # <= -1 THEN NULL WHEN 1 + # = 1 THEN # WHEN # > 1 THEN LN(1 + #) ELSE LN(1 + #) * # / ((1 + #) - 1) END"
        }
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Float) => {
            "CASE WHEN # = -1 THEN -'infinity'::DOUBLE WHEN # < -1 THEN 'nan'::DOUBLE WHEN 1 + # = 1 THEN # WHEN # > 1 THEN LN(1 + #) ELSE LN(1 + #) * # / ((1 + #) - 1) END"
        }
        MathsFunction::Secant => "1 / COS(#)",
        MathsFunction::Cosecant(AtZero::Error) => {
            "CASE WHEN # = 0 THEN error('division by zero') ELSE 1 / SIN(#) END"
        }
        MathsFunction::Cosecant(AtZero::Infinity) => "1 / SIN(#)",
        MathsFunction::Gamma(AtPole::Error) => {
            "CASE WHEN # <= 0 AND # = FLOOR(#) THEN error('out of range') ELSE gamma(#) END"
        }
        MathsFunction::Gamma(AtPole::Float) => "gamma(#)",
        MathsFunction::LogGamma(AtPole::Error) => {
            "CASE WHEN # <= 0 AND # > -'infinity'::DOUBLE AND # = FLOOR(#) THEN error('out of range') ELSE lgamma(#) END"
        }
        MathsFunction::LogGamma(AtPole::Float) => "lgamma(#)",
        MathsFunction::ErrorFunction | MathsFunction::ErrorFunctionRest => return None,
    }))
}

//! `maths`: Snowflake's SQL for maths functions whose last digits are not certain.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    AtZero, MathsFunction, MathsRules, MinusOneAndBelow, PastFloat,
};
use sqlbabel_tree::writing::models::Piece;

/// A cosecant that is NULL for zero and for an answer too large, which is for a size of at most 2 to the power of -1024. Times 2 to the power of 1023 that is 0.5.
const COSECANT_OR_NULL: &str =
    "CASE WHEN ABS(#) * 8.98846567431158e307::FLOAT <= 0.5 THEN NULL ELSE 1 / SIN(#) END";

/// The larger side is taken out of `hypot` so that no square is too large. Dividing by what `1 + #` really came to makes up for the digits it lost. `None` for other limits than Snowflake's, and for gamma and the error function, which it does not have.
pub(crate) fn maths(rules: MathsRules) -> Option<Vec<Piece>> {
    if rules.function == MathsFunction::Cosecant(AtZero::Null) {
        return (rules.past == PastFloat::NullOrZero).then(|| filled(COSECANT_OR_NULL));
    }
    if rules.past != PastFloat::InfinityOrZero {
        return None;
    }
    Some(filled(match rules.function {
        MathsFunction::LongSide => {
            "CASE WHEN ABS(#) = 'inf'::FLOAT AND @ IS NOT NULL OR ABS(@) = 'inf'::FLOAT AND # IS NOT NULL THEN 'inf'::FLOAT WHEN ABS(#) > ABS(@) THEN ABS(#) * SQRT(1 + (@ / #) * (@ / #)) WHEN @ = 0 THEN ABS(#) ELSE ABS(@) * SQRT(1 + (# / @) * (# / @)) END"
        }
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Null) => {
            "CASE WHEN # <= -1 THEN NULL WHEN 1 + # = 1 THEN # WHEN # > 1 THEN LN(1 + #) ELSE LN(1 + #) * # / ((1 + #) - 1) END"
        }
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Float) => {
            "CASE WHEN # = -1 THEN -'inf'::FLOAT WHEN # < -1 THEN 'NaN'::FLOAT WHEN 1 + # = 1 THEN # WHEN # > 1 THEN LN(1 + #) ELSE LN(1 + #) * # / ((1 + #) - 1) END"
        }
        MathsFunction::PowerOfTwo => "POWER(2::FLOAT, #)",
        MathsFunction::Secant => "1 / COS(#)",
        MathsFunction::Cosecant(AtZero::Error) => "1 / SIN(#)",
        MathsFunction::Cosecant(AtZero::Infinity) => {
            "CASE WHEN # = 0 AND CAST(# AS VARCHAR) LIKE '-%' THEN -'inf'::FLOAT WHEN # = 0 THEN 'inf'::FLOAT ELSE 1 / SIN(#) END"
        }
        MathsFunction::Cosecant(AtZero::Null)
        | MathsFunction::ErrorFunction
        | MathsFunction::ErrorFunctionRest
        | MathsFunction::Gamma(_)
        | MathsFunction::LogGamma(_) => return None,
    }))
}

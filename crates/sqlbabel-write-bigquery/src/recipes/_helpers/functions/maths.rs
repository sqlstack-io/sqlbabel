//! `maths`: BigQuery's SQL for maths functions whose last digits are not certain.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    AtZero, MathsFunction, MathsRules, MinusOneAndBelow, PastFloat,
};
use sqlbabel_tree::writing::models::Piece;

/// BigQuery's own cosecant with NULL wherever it fails.
const COSECANT_OR_NULL: &str = "SAFE.CSC(#)";

/// The larger side is taken out of `hypot` so that no square is too large. Dividing by what `1 + #` really came to makes up for the digits it lost. `None` for other limits than BigQuery's, and for gamma and the error function, which it does not have.
pub(crate) fn maths(rules: MathsRules) -> Option<Vec<Piece>> {
    if rules.function == MathsFunction::Cosecant(AtZero::Null) {
        return (rules.past == PastFloat::NullOrZero).then(|| filled(COSECANT_OR_NULL));
    }
    if rules.past != PastFloat::ErrorOrZero {
        return None;
    }
    Some(filled(match rules.function {
        MathsFunction::LongSide => {
            "CASE WHEN ABS(#) = CAST('inf' AS FLOAT64) AND @ IS NOT NULL OR ABS(@) = CAST('inf' AS FLOAT64) AND # IS NOT NULL THEN CAST('inf' AS FLOAT64) WHEN ABS(#) > ABS(@) THEN ABS(#) * SQRT(1 + (@ / #) * (@ / #)) WHEN @ = 0 THEN ABS(#) ELSE ABS(@) * SQRT(1 + (# / @) * (# / @)) END"
        }
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Null) => {
            "CASE WHEN # <= -1 THEN NULL WHEN 1 + # = 1 THEN # WHEN # > 1 THEN LN(1 + #) ELSE LN(1 + #) * # / ((1 + #) - 1) END"
        }
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Float) => {
            "CASE WHEN # = -1 THEN -CAST('inf' AS FLOAT64) WHEN # < -1 THEN CAST('nan' AS FLOAT64) WHEN 1 + # = 1 THEN # WHEN # > 1 THEN LN(1 + #) ELSE LN(1 + #) * # / ((1 + #) - 1) END"
        }
        MathsFunction::PowerOfTwo => "POWER(2, #)",
        MathsFunction::Secant => "1 / COS(#)",
        MathsFunction::Cosecant(AtZero::Error) => "CSC(#)",
        MathsFunction::Cosecant(AtZero::Infinity) => {
            "CASE WHEN # = 0 AND CAST(# AS STRING) LIKE '-%' THEN -CAST('inf' AS FLOAT64) WHEN # = 0 THEN CAST('inf' AS FLOAT64) ELSE 1 / SIN(#) END"
        }
        MathsFunction::Cosecant(AtZero::Null)
        | MathsFunction::ErrorFunction
        | MathsFunction::ErrorFunctionRest
        | MathsFunction::Gamma(_)
        | MathsFunction::LogGamma(_) => return None,
    }))
}

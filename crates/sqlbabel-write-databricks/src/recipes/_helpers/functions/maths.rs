//! `maths`: Databricks's SQL for maths functions whose last digits are not certain.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    AtZero, MathsFunction, MathsRules, MinusOneAndBelow, PastFloat,
};
use sqlbabel_tree::writing::models::Piece;

/// A cosecant that is NULL for zero and for an answer too large, which is for a size of at most 2 to the power of -1024. Times 2 to the power of 1023 that is 0.5.
const COSECANT_OR_NULL: &str =
    "CASE WHEN ABS(#) * 8.98846567431158e307D <= 0.5 THEN NULL ELSE 1 / SIN(#) END";

/// Its own functions, or the rules of the others around them. `None` for other limits than Databricks's, and for gamma and the error function, which it does not have.
pub(crate) fn maths(rules: MathsRules) -> Option<Vec<Piece>> {
    if rules.function == MathsFunction::Cosecant(AtZero::Null) {
        return (rules.past == PastFloat::NullOrZero).then(|| filled(COSECANT_OR_NULL));
    }
    if rules.past != PastFloat::InfinityOrZero {
        return None;
    }
    Some(filled(match rules.function {
        MathsFunction::LongSide => "HYPOT(#, @)",
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Null) => "LOG1P(#)",
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Float) => {
            "CASE WHEN # = -1 THEN -DOUBLE('Infinity') WHEN # < -1 THEN DOUBLE('NaN') ELSE LOG1P(#) END"
        }
        MathsFunction::PowerOfTwo => "POWER(2, #)",
        MathsFunction::Secant => "1 / COS(#)",
        MathsFunction::Cosecant(AtZero::Error) => "1 / SIN(#)",
        MathsFunction::Cosecant(AtZero::Infinity) => "CSC(#)",
        MathsFunction::Cosecant(AtZero::Null)
        | MathsFunction::ErrorFunction
        | MathsFunction::ErrorFunctionRest
        | MathsFunction::Gamma(_)
        | MathsFunction::LogGamma(_) => return None,
    }))
}

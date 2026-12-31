//! `maths`: Databricks's SQL for maths functions whose last digits are not certain.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    AtZero, MathsFunction, MathsRules, MinusOneAndBelow, PastFloat,
};
use sqlbabel_tree::writing::models::Piece;

/// Its own functions, or the rules of the others around them. `None` for other limits than Databricks's, and for gamma and the error function, which it does not have.
pub(crate) fn maths(rules: MathsRules) -> Option<Vec<Piece>> {
    if rules.past != PastFloat::InfinityOrZero {
        return None;
    }
    Some(filled(match rules.function {
        MathsFunction::LongSide => "HYPOT(#, @)",
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Null) => "LOG1P(#)",
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Float) => {
            "CASE WHEN # = -1 THEN -DOUBLE('Infinity') WHEN # < -1 THEN DOUBLE('NaN') ELSE LOG1P(#) END"
        }
        MathsFunction::Secant => "1 / COS(#)",
        MathsFunction::Cosecant(AtZero::Error) => "1 / SIN(#)",
        MathsFunction::Cosecant(AtZero::Infinity) => "CSC(#)",
        MathsFunction::ErrorFunction
        | MathsFunction::ErrorFunctionRest
        | MathsFunction::Gamma(_)
        | MathsFunction::LogGamma(_) => return None,
    }))
}

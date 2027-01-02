//! `maths`: PostgreSQL's SQL for maths functions whose last digits are not certain.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    AtPole, AtZero, MathsFunction, MathsRules, MinusOneAndBelow, PastFloat,
};
use sqlbabel_tree::writing::models::Piece;

/// A cosecant that is NULL for zero and for an answer too large, which is for a size of at most 2 to the power of -1024. Times 2 to the power of 1023 that is 0.5. PostgreSQL fails when that product is too large, so numbers above 1 come first.
const COSECANT_OR_NULL: &str = "CASE WHEN ABS(#) = 'Infinity'::float8 THEN 'NaN'::float8 WHEN ABS(#) > 1 THEN 1 / SIN(#) WHEN ABS(#) * 8.98846567431158e307::float8 <= 0.5 THEN NULL ELSE 1 / SIN(#) END";

/// PostgreSQL's distance between two points is C's `hypot`. It gives infinity past the limits, and `erfc` gives zero, where the other functions fail. Its cosine and sine fail for an infinity. `None` for other limits than these.
pub(crate) fn maths(rules: MathsRules) -> Option<Vec<Piece>> {
    if rules.function == MathsFunction::Cosecant(AtZero::Null) {
        return (rules.past == PastFloat::NullOrZero).then(|| filled(COSECANT_OR_NULL));
    }
    let past = match rules.function {
        MathsFunction::LongSide
        | MathsFunction::ErrorFunction
        | MathsFunction::ErrorFunctionRest => PastFloat::InfinityOrZero,
        _ => PastFloat::Error,
    };
    if rules.past != past {
        return None;
    }
    Some(filled(match rules.function {
        MathsFunction::LongSide => "point(0, 0) <-> point(#, @)",
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Null) => {
            "CASE WHEN # <= -1 THEN NULL WHEN 1 + # = 1 THEN # WHEN # > 1 THEN LN(1 + #) ELSE LN(1 + #) * # / ((1 + #) - 1) END"
        }
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Float) => {
            "CASE WHEN # = -1 THEN -'Infinity'::float8 WHEN # < -1 THEN 'NaN'::float8 WHEN 1 + # = 1 THEN # WHEN # > 1 THEN LN(1 + #) ELSE LN(1 + #) * # / ((1 + #) - 1) END"
        }
        MathsFunction::PowerOfTwo => "POWER(2::float8, #)",
        MathsFunction::Secant => {
            "CASE WHEN ABS(#) = 'Infinity'::float8 THEN 'NaN'::float8 ELSE 1 / COS(#) END"
        }
        MathsFunction::Cosecant(AtZero::Error) => {
            "CASE WHEN ABS(#) = 'Infinity'::float8 THEN 'NaN'::float8 ELSE 1 / SIN(#) END"
        }
        MathsFunction::Cosecant(AtZero::Null) => return None,
        MathsFunction::Cosecant(AtZero::Infinity) => {
            "CASE WHEN # = 0 AND CAST(# AS text) LIKE '-%' THEN -'Infinity'::float8 WHEN # = 0 THEN 'Infinity'::float8 WHEN ABS(#) = 'Infinity'::float8 THEN 'NaN'::float8 ELSE 1 / SIN(#) END"
        }
        MathsFunction::ErrorFunction => "erf(#)",
        MathsFunction::ErrorFunctionRest => "erfc(#)",
        MathsFunction::Gamma(AtPole::Error) => "gamma(#)",
        MathsFunction::Gamma(AtPole::Float) => {
            "CASE WHEN # = 0 AND CAST(# AS text) LIKE '-%' THEN -'Infinity'::float8 WHEN # = 0 THEN 'Infinity'::float8 WHEN # < 0 AND # = FLOOR(#) THEN 'NaN'::float8 ELSE gamma(#) END"
        }
        MathsFunction::LogGamma(AtPole::Error) => "lgamma(#)",
        MathsFunction::LogGamma(AtPole::Float) => {
            "CASE WHEN # <= 0 AND # = FLOOR(#) THEN 'Infinity'::float8 ELSE lgamma(#) END"
        }
    }))
}

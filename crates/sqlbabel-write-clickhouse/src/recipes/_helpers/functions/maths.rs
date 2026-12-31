//! `maths`: ClickHouse's SQL for maths functions whose last digits are not certain.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{
    AtPole, AtZero, MathsFunction, MathsRules, MinusOneAndBelow, PastFloat,
};
use sqlbabel_tree::writing::models::Piece;

/// Its own functions, or the rules of the others around them. `throwIf` holds the whole test, as in a divide. Its `lgamma` can be off by more than 2 beside a whole number below zero, so below zero the number is turned over instead, and its `log` loses digits on some versions, so `log2` is used. `None` for other limits than ClickHouse's.
pub(crate) fn maths(rules: MathsRules) -> Option<Vec<Piece>> {
    if rules.past != PastFloat::InfinityOrZero {
        return None;
    }
    Some(filled(match rules.function {
        MathsFunction::LongSide => "hypot(#, @)",
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Null) => {
            "CASE WHEN # <= -1 THEN NULL ELSE log1p(#) END"
        }
        MathsFunction::LogOfOnePlus(MinusOneAndBelow::Float) => "log1p(#)",
        MathsFunction::Secant => "1 / COS(#)",
        MathsFunction::Cosecant(AtZero::Error) => {
            "if(throwIf(# = 0, 'division by zero'), NULL, 1 / SIN(#))"
        }
        MathsFunction::Cosecant(AtZero::Infinity) => "1 / SIN(#)",
        MathsFunction::ErrorFunction => "erf(#)",
        MathsFunction::ErrorFunctionRest => "erfc(#)",
        MathsFunction::Gamma(AtPole::Error) => {
            "if(throwIf(# <= 0 AND # = floor(#), 'out of range'), NULL, tgamma(#))"
        }
        MathsFunction::Gamma(AtPole::Float) => "tgamma(#)",
        MathsFunction::LogGamma(AtPole::Error) => {
            "if(throwIf(# <= 0 AND # > -inf AND # = floor(#), 'out of range'), NULL, multiIf(# < 0 AND # = floor(#), inf, # < 0 AND # > -1e-20, -log2(-#) * 0.6931471805599453, # < 0, log2(abs(pi() / (# * sin(pi() * (# - round(#)))))) * 0.6931471805599453 - lgamma(-#), lgamma(#)))"
        }
        MathsFunction::LogGamma(AtPole::Float) => {
            "multiIf(# < 0 AND # = floor(#), inf, # < 0 AND # > -1e-20, -log2(-#) * 0.6931471805599453, # < 0, log2(abs(pi() / (# * sin(pi() * (# - round(#)))))) * 0.6931471805599453 - lgamma(-#), lgamma(#))"
        }
    }))
}

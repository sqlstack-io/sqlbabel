//! `float_remainder`: DuckDB's SQL for a remainder of floating-point numbers.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{FloatOnZero, FloatRemainderRule, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// `%` is exact, and a divided remainder is written out. Both give NaN on zero. Where the dividend must not stay below zero, the lowest divisor of all fails on purpose, as ClickHouse does.
pub(crate) fn float_remainder(
    rule: FloatRemainderRule,
    on_zero: FloatOnZero,
) -> Option<Vec<Piece>> {
    Some(filled(match (rule, on_zero) {
        (FloatRemainderRule::Exact(..), FloatOnZero::InfinityOrNan) => "# % @",
        (FloatRemainderRule::Exact(..), FloatOnZero::Error) => {
            "CASE WHEN @ = 0 AND # IS NOT NULL THEN error('division by zero') ELSE # % @ END"
        }
        (FloatRemainderRule::Divided(PastFloat::InfinityOrZero), FloatOnZero::InfinityOrNan) => {
            "# - @ * trunc(# / @)"
        }
        (FloatRemainderRule::Divided(PastFloat::InfinityOrZero), FloatOnZero::Error) => {
            "CASE WHEN @ = 0 AND # IS NOT NULL THEN error('division by zero') ELSE # - @ * trunc(# / @) END"
        }
        (FloatRemainderRule::ExactPlusDivisor, FloatOnZero::InfinityOrNan) => {
            "CASE WHEN # % @ < 0 THEN (# % @ + @) % @ ELSE # % @ END"
        }
        (FloatRemainderRule::ExactPlusDivisor, FloatOnZero::Error) => {
            "CASE WHEN @ = 0 AND # IS NOT NULL THEN error('division by zero') WHEN # % @ < 0 THEN (# % @ + @) % @ ELSE # % @ END"
        }
        (
            FloatRemainderRule::DividedPlusSize(PastFloat::InfinityOrZero),
            FloatOnZero::InfinityOrNan,
        ) => {
            "CASE WHEN @ = CAST('-1.7976931348623157e308' AS DOUBLE) AND # > @ AND # < 0 THEN error('the lowest divisor is out of range') WHEN # - @ * trunc(# / @) < 0 THEN # - @ * trunc(# / @) + abs(@) ELSE # - @ * trunc(# / @) END"
        }
        _ => return None,
    }))
}

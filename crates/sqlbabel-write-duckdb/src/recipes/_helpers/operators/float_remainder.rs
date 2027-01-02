//! `float_remainder`: DuckDB's SQL for a remainder of floating-point numbers.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{FloatOnZero, FloatRemainderRule, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// `%` is exact, and a divided remainder is written out. Both give NaN on zero.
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
        _ => return None,
    }))
}

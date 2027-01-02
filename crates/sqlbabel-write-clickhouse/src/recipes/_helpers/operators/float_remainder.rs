//! `float_remainder`: ClickHouse's SQL for a remainder of floating-point numbers.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::guarded_remainder::guarded_remainder;
use sqlbabel_tree::operations::models::{FloatOnZero, FloatRemainderRule, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// `%` divides, and gives NaN on zero.
pub(crate) fn float_remainder(
    rule: FloatRemainderRule,
    on_zero: FloatOnZero,
) -> Option<Vec<Piece>> {
    Some(filled(match (rule, on_zero) {
        (FloatRemainderRule::Exact(_, divisor), _) => return guarded_remainder(divisor),
        (FloatRemainderRule::Divided(PastFloat::InfinityOrZero), FloatOnZero::InfinityOrNan) => {
            "# % @"
        }
        (FloatRemainderRule::Divided(PastFloat::InfinityOrZero), FloatOnZero::Error) => {
            "if(throwIf(@ = 0 AND # IS NOT NULL, 'division by zero'), NULL, # % @)"
        }
        (
            FloatRemainderRule::DividedPlusSize(PastFloat::InfinityOrZero),
            FloatOnZero::InfinityOrNan,
        ) => "positiveModulo(#, @)",
        _ => return None,
    }))
}

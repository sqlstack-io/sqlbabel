//! `float_remainder`: BigQuery's SQL for a remainder of floating-point numbers.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::guarded_remainder::guarded_remainder;
use sqlbabel_tree::operations::models::{FloatOnZero, FloatRemainderRule, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// BigQuery's `MOD` takes no floating-point number. Only its divide can go past the limits without failing: a multiply or a subtract that does fails.
pub(crate) fn float_remainder(
    rule: FloatRemainderRule,
    on_zero: FloatOnZero,
) -> Option<Vec<Piece>> {
    Some(filled(match (rule, on_zero) {
        (FloatRemainderRule::Exact(_, divisor), _) => return guarded_remainder(divisor),
        (FloatRemainderRule::Divided(PastFloat::ErrorOrZero), FloatOnZero::InfinityOrNan) => {
            "# - @ * TRUNC(IEEE_DIVIDE(#, @))"
        }
        (FloatRemainderRule::Divided(PastFloat::ErrorOrZero), FloatOnZero::Error) => {
            "IF(@ = 0 AND # IS NOT NULL, ERROR('division by zero'), # - @ * TRUNC(IEEE_DIVIDE(#, @)))"
        }
        _ => return None,
    }))
}

//! `float_remainder`: BigQuery's SQL for a remainder of floating-point numbers.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::guarded_remainder::guarded_remainder;
use sqlbabel_tree::operations::models::{FloatOnZero, FloatRemainderRule, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// BigQuery's `MOD` takes no floating-point number. Only its divide can go past the limits without failing: a multiply or a subtract that does fails. The lowest divisor of all fails on purpose where ClickHouse's `positiveModulo` does.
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
        (
            FloatRemainderRule::DividedPlusSize(PastFloat::ErrorOrZero),
            FloatOnZero::InfinityOrNan,
        ) => {
            "CASE WHEN @ = CAST('-1.7976931348623157e308' AS FLOAT64) AND # > @ AND # < 0 THEN ERROR('the lowest divisor is out of range') WHEN # - @ * TRUNC(IEEE_DIVIDE(#, @)) < 0 THEN # - @ * TRUNC(IEEE_DIVIDE(#, @)) + ABS(@) ELSE # - @ * TRUNC(IEEE_DIVIDE(#, @)) END"
        }
        _ => return None,
    }))
}

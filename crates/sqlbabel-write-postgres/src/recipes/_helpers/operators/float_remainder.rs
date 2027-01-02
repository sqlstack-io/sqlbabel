//! `float_remainder`: PostgreSQL's SQL for a remainder of floating-point numbers.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::guarded_remainder::guarded_remainder;
use sqlbabel_tree::operations::models::{FloatOnZero, FloatRemainderRule, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// PostgreSQL's `%` takes no floating-point number. Every step fails past the limits, and the divide on zero unless the dividend is NaN. The lowest divisor of all fails on purpose where ClickHouse's `positiveModulo` does, by going past the limits.
pub(crate) fn float_remainder(
    rule: FloatRemainderRule,
    on_zero: FloatOnZero,
) -> Option<Vec<Piece>> {
    Some(filled(match (rule, on_zero) {
        (FloatRemainderRule::Exact(_, divisor), _) => return guarded_remainder(divisor),
        (FloatRemainderRule::Divided(PastFloat::Error), FloatOnZero::ErrorUnlessNan) => {
            "# - @ * trunc(# / @)"
        }
        (FloatRemainderRule::Divided(PastFloat::Error), FloatOnZero::Error) => {
            "# - @ * trunc(CASE WHEN @ = 0 AND # = 'NaN' THEN 1 ELSE # END / @)"
        }
        (FloatRemainderRule::Divided(PastFloat::Error), FloatOnZero::InfinityOrNan) => {
            "CASE WHEN @ = 0 THEN # * CAST('NaN' AS float8) ELSE # - @ * trunc(# / @) END"
        }
        (FloatRemainderRule::DividedPlusSize(PastFloat::Error), FloatOnZero::ErrorUnlessNan) => {
            "CASE WHEN @ = CAST('-1.7976931348623157e308' AS float8) AND # > @ AND # < 0 THEN @ * 10 WHEN # - @ * trunc(# / @) < 0 THEN # - @ * trunc(# / @) + abs(@) ELSE # - @ * trunc(# / @) END"
        }
        (FloatRemainderRule::DividedPlusSize(PastFloat::Error), FloatOnZero::InfinityOrNan) => {
            "CASE WHEN @ = CAST('-1.7976931348623157e308' AS float8) AND # > @ AND # < 0 THEN @ * 10 WHEN @ = 0 THEN # * CAST('NaN' AS float8) WHEN # - @ * trunc(# / @) < 0 THEN # - @ * trunc(# / @) + abs(@) ELSE # - @ * trunc(# / @) END"
        }
        _ => return None,
    }))
}

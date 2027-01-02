//! `float_remainder`: Snowflake's SQL for a remainder of floating-point numbers.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::guarded_remainder::guarded_remainder;
use sqlbabel_tree::operations::models::{FloatOnZero, FloatRemainderRule, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// `%` divides, and fails on zero. The lowest divisor of all fails on purpose where ClickHouse's `positiveModulo` does, as a cast that is out of range.
pub(crate) fn float_remainder(
    rule: FloatRemainderRule,
    on_zero: FloatOnZero,
) -> Option<Vec<Piece>> {
    Some(filled(match (rule, on_zero) {
        (FloatRemainderRule::Exact(_, divisor), _) => return guarded_remainder(divisor),
        (FloatRemainderRule::Divided(PastFloat::InfinityOrZero), FloatOnZero::Error) => "# % @",
        (FloatRemainderRule::Divided(PastFloat::InfinityOrZero), FloatOnZero::InfinityOrNan) => {
            "CASE WHEN @ = 0 THEN # * 'NaN'::FLOAT ELSE # % @ END"
        }
        (FloatRemainderRule::DividedPlusSize(PastFloat::InfinityOrZero), FloatOnZero::Error) => {
            "CASE WHEN @ = CAST('-1.7976931348623157e308' AS FLOAT) AND # > @ AND # < 0 THEN CAST(@ AS INT) WHEN # % @ < 0 THEN # % @ + ABS(@) ELSE # % @ END"
        }
        (
            FloatRemainderRule::DividedPlusSize(PastFloat::InfinityOrZero),
            FloatOnZero::InfinityOrNan,
        ) => {
            "CASE WHEN @ = CAST('-1.7976931348623157e308' AS FLOAT) AND # > @ AND # < 0 THEN CAST(@ AS INT) WHEN @ = 0 THEN # * 'NaN'::FLOAT WHEN # % @ < 0 THEN # % @ + ABS(@) ELSE # % @ END"
        }
        _ => return None,
    }))
}

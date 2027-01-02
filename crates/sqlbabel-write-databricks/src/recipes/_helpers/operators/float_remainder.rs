//! `float_remainder`: Databricks's SQL for a remainder of floating-point numbers.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{FloatOnZero, FloatRemainderRule, FloatWidth, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// `%` is exact and fails on zero. In a divided remainder the cast cuts a quotient below 2^52, and a larger one is whole already. Adding 0 takes the sign off a zero, as the warehouses that divide do. `zip_with` works a remainder out once and then uses it by name. The lowest divisor of all fails on purpose where ClickHouse's `positiveModulo` does.
pub(crate) fn float_remainder(
    rule: FloatRemainderRule,
    on_zero: FloatOnZero,
) -> Option<Vec<Piece>> {
    Some(filled(match (rule, on_zero) {
        (FloatRemainderRule::Exact(..), FloatOnZero::Error) => "# % @",
        (FloatRemainderRule::Exact(FloatWidth::Single, _), FloatOnZero::InfinityOrNan) => {
            "CASE WHEN @ = 0 THEN # * FLOAT('NaN') ELSE # % @ END"
        }
        (FloatRemainderRule::Exact(FloatWidth::Double, _), FloatOnZero::InfinityOrNan) => {
            "CASE WHEN @ = 0 THEN # * DOUBLE('NaN') ELSE # % @ END"
        }
        (FloatRemainderRule::Divided(PastFloat::InfinityOrZero), FloatOnZero::Error) => {
            "# - @ * CASE WHEN ABS(# / @) < 4503599627370496 THEN CAST(# / @ AS BIGINT) ELSE # / @ END + 0D"
        }
        (FloatRemainderRule::Divided(PastFloat::InfinityOrZero), FloatOnZero::InfinityOrNan) => {
            "CASE WHEN @ = 0 THEN # * DOUBLE('NaN') ELSE # - @ * CASE WHEN ABS(# / @) < 4503599627370496 THEN CAST(# / @ AS BIGINT) ELSE # / @ END + 0D END"
        }
        (FloatRemainderRule::ExactPlusDivisor, FloatOnZero::Error) => "pmod(#, @)",
        (FloatRemainderRule::DividedPlusSize(PastFloat::InfinityOrZero), FloatOnZero::Error) => {
            "CASE WHEN @ = CAST('-1.7976931348623157e308' AS DOUBLE) AND # > @ AND # < 0 THEN raise_error('the lowest divisor is out of range') ELSE zip_with(array(# - @ * CASE WHEN ABS(# / @) < 4503599627370496 THEN CAST(# / @ AS BIGINT) ELSE # / @ END + 0D), array(ABS(@)), (r, d) -> IF(r < 0, r + d, r))[0] END"
        }
        (
            FloatRemainderRule::DividedPlusSize(PastFloat::InfinityOrZero),
            FloatOnZero::InfinityOrNan,
        ) => {
            "CASE WHEN @ = CAST('-1.7976931348623157e308' AS DOUBLE) AND # > @ AND # < 0 THEN raise_error('the lowest divisor is out of range') WHEN @ = 0 THEN # * DOUBLE('NaN') ELSE zip_with(array(# - @ * CASE WHEN ABS(# / @) < 4503599627370496 THEN CAST(# / @ AS BIGINT) ELSE # / @ END + 0D), array(ABS(@)), (r, d) -> IF(r < 0, r + d, r))[0] END"
        }
        _ => return None,
    }))
}

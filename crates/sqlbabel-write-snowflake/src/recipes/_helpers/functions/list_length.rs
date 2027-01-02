//! `list_length`: Snowflake's SQL for the length of a list as a vector.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{LengthOf, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// A list holds values of any type there, so each is cast.
pub(crate) fn list_length(of: LengthOf, past: PastFloat) -> Option<Vec<Piece>> {
    let sql = match of {
        LengthOf::Sizes => {
            "CASE WHEN ARRAY_SIZE(ARRAY_COMPACT(#)) < ARRAY_SIZE(#) THEN CAST('NULL in a list' AS FLOAT) ELSE REDUCE(#, 0::FLOAT, (s, x) -> s + ABS(x::FLOAT)) END"
        }
        LengthOf::Squares => {
            "CASE WHEN ARRAY_SIZE(ARRAY_COMPACT(#)) < ARRAY_SIZE(#) THEN CAST('NULL in a list' AS FLOAT) ELSE SQRT(REDUCE(#, 0::FLOAT, (s, x) -> s + x::FLOAT * x::FLOAT)) END"
        }
        LengthOf::SquaresSum => {
            "CASE WHEN ARRAY_SIZE(ARRAY_COMPACT(#)) < ARRAY_SIZE(#) THEN CAST('NULL in a list' AS FLOAT) ELSE REDUCE(#, 0::FLOAT, (s, x) -> s + x::FLOAT * x::FLOAT) END"
        }
        LengthOf::Largest => {
            "CASE WHEN ARRAY_SIZE(ARRAY_COMPACT(#)) < ARRAY_SIZE(#) THEN CAST('NULL in a list' AS FLOAT) ELSE REDUCE(#, 0::FLOAT, (s, x) -> CASE WHEN x::FLOAT = 'NaN'::FLOAT THEN s ELSE GREATEST(s, ABS(x::FLOAT)) END) END"
        }
    };
    (past == PastFloat::InfinityOrZero).then(|| filled(sql))
}

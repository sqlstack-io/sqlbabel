//! `list_length`: Databricks's SQL for the length of a list as a vector.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{LengthOf, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// Its `vector_norm` takes only 32-bit numbers.
pub(crate) fn list_length(of: LengthOf, past: PastFloat) -> Option<Vec<Piece>> {
    let sql = match of {
        LengthOf::Sizes => {
            "CASE WHEN exists(#, x -> x IS NULL) THEN CAST(RAISE_ERROR('NULL in a list') AS DOUBLE) ELSE aggregate(#, 0D, (s, x) -> s + abs(x)) END"
        }
        LengthOf::Squares => {
            "CASE WHEN exists(#, x -> x IS NULL) THEN CAST(RAISE_ERROR('NULL in a list') AS DOUBLE) ELSE sqrt(aggregate(#, 0D, (s, x) -> s + x * x)) END"
        }
        LengthOf::SquaresSum => {
            "CASE WHEN exists(#, x -> x IS NULL) THEN CAST(RAISE_ERROR('NULL in a list') AS DOUBLE) ELSE aggregate(#, 0D, (s, x) -> s + x * x) END"
        }
        LengthOf::Largest => {
            "CASE WHEN exists(#, x -> x IS NULL) THEN CAST(RAISE_ERROR('NULL in a list') AS DOUBLE) ELSE aggregate(#, 0D, (s, x) -> CASE WHEN isnan(x) THEN s ELSE greatest(s, abs(x)) END) END"
        }
    };
    (past == PastFloat::InfinityOrZero).then(|| filled(sql))
}

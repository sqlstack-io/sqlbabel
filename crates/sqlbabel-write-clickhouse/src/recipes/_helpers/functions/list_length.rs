//! `list_length`: ClickHouse's SQL for the length of a list as a vector.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{LengthOf, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// Its lists of numbers hold no NULL, neither as the list nor inside it.
pub(crate) fn list_length(of: LengthOf, past: PastFloat) -> Option<Vec<Piece>> {
    let sql = match of {
        LengthOf::Sizes => "L1Norm(#)",
        LengthOf::Squares => "L2Norm(#)",
        LengthOf::Largest => "LinfNorm(#)",
    };
    (past == PastFloat::InfinityOrZero).then(|| filled(sql))
}

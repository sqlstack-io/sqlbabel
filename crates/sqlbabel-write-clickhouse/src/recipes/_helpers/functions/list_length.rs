//! `list_length`: ClickHouse's SQL for the length of a list as a vector.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{LengthOf, ListNulls, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// Its lists of numbers hold no NULL, neither as the list nor inside it. So it has no SQL for a list where one is possible.
pub(crate) fn list_length(of: LengthOf, past: PastFloat, nulls: ListNulls) -> Option<Vec<Piece>> {
    let sql = match of {
        LengthOf::Sizes => "L1Norm(#)",
        LengthOf::Squares => "L2Norm(#)",
        LengthOf::SquaresSum => "L2SquaredNorm(#)",
        LengthOf::Largest => "LinfNorm(#)",
    };
    (past == PastFloat::InfinityOrZero && nulls == ListNulls::Never).then(|| filled(sql))
}

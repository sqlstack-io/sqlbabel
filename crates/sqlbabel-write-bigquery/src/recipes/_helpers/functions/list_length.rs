//! `list_length`: BigQuery's SQL for the length of a list as a vector.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{LengthOf, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// Its own function fails on a NULL inside by itself. It gives infinity for squares too large to add, where `SUM` would fail even in a branch of `CASE` that is not taken.
pub(crate) fn list_length(of: LengthOf, past: PastFloat) -> Option<Vec<Piece>> {
    let sql = match of {
        LengthOf::Sizes => "ML.LP_NORM(#, 1.0)",
        LengthOf::Squares => "ML.LP_NORM(#, 2.0)",
        LengthOf::SquaresSum => {
            "CASE WHEN # IS NULL THEN NULL ELSE (SELECT COALESCE(SUM(CASE WHEN n < CAST('inf' AS FLOAT64) THEN x * x ELSE n END), 0) FROM UNNEST(#) AS x, (SELECT ML.LP_NORM(#, 2.0) AS n)) END"
        }
        LengthOf::Largest => "ML.LP_NORM(#, CAST('inf' AS FLOAT64))",
    };
    (past == PastFloat::InfinityOrZero).then(|| filled(sql))
}

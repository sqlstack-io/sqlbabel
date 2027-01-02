//! `list_length`: DuckDB's SQL for the length of a list as a vector.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{LengthOf, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// Its sum and its largest of an empty list are NULL.
pub(crate) fn list_length(of: LengthOf, past: PastFloat) -> Option<Vec<Piece>> {
    let sql = match of {
        LengthOf::Sizes => {
            "CASE WHEN # IS NULL THEN NULL WHEN len(list_filter(#, lambda x: x IS NULL)) > 0 THEN error('NULL in a list') ELSE coalesce(list_sum(list_transform(#, lambda x: abs(x))), 0) END"
        }
        LengthOf::Squares => {
            "CASE WHEN # IS NULL THEN NULL WHEN len(list_filter(#, lambda x: x IS NULL)) > 0 THEN error('NULL in a list') ELSE sqrt(coalesce(list_sum(list_transform(#, lambda x: x * x)), 0)) END"
        }
        LengthOf::SquaresSum => {
            "CASE WHEN # IS NULL THEN NULL WHEN len(list_filter(#, lambda x: x IS NULL)) > 0 THEN error('NULL in a list') ELSE coalesce(list_sum(list_transform(#, lambda x: x * x)), 0) END"
        }
        LengthOf::Largest => {
            "CASE WHEN # IS NULL THEN NULL WHEN len(list_filter(#, lambda x: x IS NULL)) > 0 THEN error('NULL in a list') ELSE coalesce(list_max(list_transform(list_filter(#, lambda x: NOT isnan(x)), lambda x: abs(x))), 0) END"
        }
    };
    (past == PastFloat::InfinityOrZero).then(|| filled(sql))
}

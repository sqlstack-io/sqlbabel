//! `list_product`: Databricks's SQL for the product of a list in order.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{EmptyProduct, ListNulls, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// `aggregate` goes through a list from the first to the last.
pub(crate) fn list_product(
    empty: EmptyProduct,
    past: PastFloat,
    nulls: ListNulls,
) -> Option<Vec<Piece>> {
    let sql = match (empty, nulls) {
        (EmptyProduct::Null, _) => {
            "CASE WHEN exists(#, x -> x IS NOT NULL) THEN aggregate(#, 1D, (s, x) -> s * coalesce(x, 1D)) END"
        }
        (EmptyProduct::Zero, ListNulls::Never) => {
            "CASE WHEN size(#) = 0 THEN 0D ELSE aggregate(#, 1D, (s, x) -> s * x) END"
        }
        (EmptyProduct::Zero, ListNulls::Possible) => return None,
    };
    (past == PastFloat::InfinityOrZero).then(|| filled(sql))
}

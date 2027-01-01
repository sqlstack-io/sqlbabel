//! `list_product`: DuckDB's SQL for the product of a list in order.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{EmptyProduct, ListNulls, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// Its own function skips NULL.
pub(crate) fn list_product(
    empty: EmptyProduct,
    past: PastFloat,
    nulls: ListNulls,
) -> Option<Vec<Piece>> {
    let sql = match (empty, nulls) {
        (EmptyProduct::Null, _) => "list_product(#)",
        (EmptyProduct::Zero, ListNulls::Never) => {
            "CASE WHEN len(#) = 0 THEN 0 ELSE list_product(#) END"
        }
        (EmptyProduct::Zero, ListNulls::Possible) => return None,
    };
    (past == PastFloat::InfinityOrZero).then(|| filled(sql))
}

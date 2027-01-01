//! `list_product`: ClickHouse's SQL for the product of a list in order.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{EmptyProduct, ListNulls, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// Its lists of numbers hold no NULL, neither as the list nor inside it. So it has no SQL for a list where one is possible.
pub(crate) fn list_product(
    empty: EmptyProduct,
    past: PastFloat,
    nulls: ListNulls,
) -> Option<Vec<Piece>> {
    let sql = match (empty, nulls) {
        (EmptyProduct::Zero, ListNulls::Never) => "arrayProduct(#)",
        (EmptyProduct::Null, ListNulls::Never) => "if(empty(#), NULL, arrayProduct(#))",
        (_, ListNulls::Possible) => return None,
    };
    (past == PastFloat::InfinityOrZero).then(|| filled(sql))
}

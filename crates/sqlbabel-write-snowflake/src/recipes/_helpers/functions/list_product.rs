//! `list_product`: Snowflake's SQL for the product of a list in order.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{EmptyProduct, ListNulls, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// A list holds values of any type there, so each is cast.
pub(crate) fn list_product(
    empty: EmptyProduct,
    past: PastFloat,
    nulls: ListNulls,
) -> Option<Vec<Piece>> {
    let sql = match (empty, nulls) {
        (EmptyProduct::Null, _) => {
            "CASE WHEN ARRAY_SIZE(ARRAY_COMPACT(#)) > 0 THEN REDUCE(ARRAY_COMPACT(#), 1::FLOAT, (s, x) -> s * x::FLOAT) END"
        }
        (EmptyProduct::Zero, ListNulls::Never) => {
            "CASE WHEN ARRAY_SIZE(#) = 0 THEN 0::FLOAT ELSE REDUCE(#, 1::FLOAT, (s, x) -> s * x::FLOAT) END"
        }
        (EmptyProduct::Zero, ListNulls::Possible) => return None,
    };
    (past == PastFloat::InfinityOrZero).then(|| filled(sql))
}

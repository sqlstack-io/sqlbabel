//! `list_product`: PostgreSQL's SQL for the product of a list in order.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{EmptyProduct, ListNulls, PastFloat};
use sqlbabel_tree::writing::models::Piece;

/// It has no function for this, so a query inside goes from one number to the next. A step past the limits of floating point fails there, whatever comes after.
pub(crate) fn list_product(
    empty: EmptyProduct,
    past: PastFloat,
    nulls: ListNulls,
) -> Option<Vec<Piece>> {
    let sql = match (empty, nulls) {
        (EmptyProduct::Null, _) => {
            "(WITH RECURSIVE t(i, x) AS (SELECT row_number() OVER (ORDER BY i), x FROM unnest(#) WITH ORDINALITY AS u(x, i) WHERE x IS NOT NULL), r(i, p) AS (SELECT 0::bigint, 1::float8 UNION ALL SELECT t.i, r.p * t.x FROM r JOIN t ON t.i = r.i + 1) SELECT CASE WHEN i > 0 THEN p END FROM r ORDER BY i DESC LIMIT 1)"
        }
        (EmptyProduct::Zero, ListNulls::Never) => {
            "(WITH RECURSIVE t(x, i) AS (SELECT * FROM unnest(#) WITH ORDINALITY), r(i, p) AS (SELECT 0::bigint, 1::float8 UNION ALL SELECT t.i, r.p * t.x FROM r JOIN t ON t.i = r.i + 1) SELECT CASE WHEN i > 0 THEN p ELSE 0 END FROM r ORDER BY i DESC LIMIT 1)"
        }
        (EmptyProduct::Zero, ListNulls::Possible) => return None,
    };
    (past == PastFloat::Error).then(|| filled(sql))
}

//! `float_to_decimal`: PostgreSQL's SQL for a floating-point number as a decimal.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::DecimalType;
use sqlbabel_tree::writing::models::Piece;

/// The one type this was measured on, which is the one Databricks rounds in.
const MEASURED: DecimalType = DecimalType {
    precision: 30,
    scale: 15,
};

/// Its text of a number is the shortest one. A `numeric` with digits holds NaN, so NaN becomes a number that the type does not hold.
pub(crate) fn float_to_decimal(result: DecimalType) -> Option<Vec<Piece>> {
    (result == MEASURED).then(|| {
        filled("CAST(CAST(CASE WHEN # = 'NaN' THEN 1e15 ELSE # END AS text) AS numeric(30, 15))")
    })
}

//! `float_to_decimal`: PostgreSQL's SQL for a floating-point number as a decimal.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::DecimalType;
use sqlbabel_tree::writing::models::Piece;

/// The type Databricks rounds a 64-bit number in.
const DOUBLE: DecimalType = DecimalType {
    precision: 30,
    scale: 15,
};
/// The type Databricks rounds a 32-bit number in.
const SINGLE: DecimalType = DecimalType {
    precision: 14,
    scale: 7,
};

/// Its text of a number is the shortest one. A `numeric` with digits holds NaN, so NaN becomes a number that the type does not hold. A 32-bit number becomes a 64-bit one first, because its own text is shorter.
pub(crate) fn float_to_decimal(result: DecimalType) -> Option<Vec<Piece>> {
    match result {
        DOUBLE => Some(filled(
            "CAST(CAST(CASE WHEN # = 'NaN' THEN 1e15 ELSE # END AS text) AS numeric(30, 15))",
        )),
        SINGLE => Some(filled(
            "CAST(CAST(CASE WHEN # = 'NaN' THEN 1e7 ELSE # END AS float8) AS numeric(14, 7))",
        )),
        _ => None,
    }
}

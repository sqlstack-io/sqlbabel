//! `float_to_decimal`: DuckDB's SQL for a floating-point number as a decimal.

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

/// Its text of a number is the shortest one. The cast from a text rounds halves away from zero, and fails on NaN and infinity. Its cast of a 32-bit number rounds the exact one, which gives the same.
pub(crate) fn float_to_decimal(result: DecimalType) -> Option<Vec<Piece>> {
    match result {
        DOUBLE => Some(filled("CAST(CAST(# AS VARCHAR) AS DECIMAL(30, 15))")),
        SINGLE => Some(filled("CAST(# AS DECIMAL(14, 7))")),
        _ => None,
    }
}

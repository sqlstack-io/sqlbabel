//! `float_to_decimal`: DuckDB's SQL for a floating-point number as a decimal.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::DecimalType;
use sqlbabel_tree::writing::models::Piece;

/// The one type this was measured on, which is the one Databricks rounds in.
const MEASURED: DecimalType = DecimalType {
    precision: 30,
    scale: 15,
};

/// Its text of a number is the shortest one. The cast from a text rounds halves away from zero, and fails on NaN and infinity.
pub(crate) fn float_to_decimal(result: DecimalType) -> Option<Vec<Piece>> {
    (result == MEASURED).then(|| filled("CAST(CAST(# AS VARCHAR) AS DECIMAL(30, 15))"))
}

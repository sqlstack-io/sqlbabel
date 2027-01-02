//! `float_to_decimal`: Databricks's SQL for a floating-point number as a decimal.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::DecimalType;
use sqlbabel_tree::writing::models::Piece;

/// The one type this was measured on, which is the one Databricks rounds in.
const MEASURED: DecimalType = DecimalType {
    precision: 30,
    scale: 15,
};

/// Its own cast is this one.
pub(crate) fn float_to_decimal(result: DecimalType) -> Option<Vec<Piece>> {
    (result == MEASURED).then(|| filled("CAST(# AS DECIMAL(30, 15))"))
}

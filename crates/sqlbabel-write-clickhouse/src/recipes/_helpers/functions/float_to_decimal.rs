//! `float_to_decimal`: ClickHouse's SQL for a floating-point number as a decimal.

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

/// Its text of a number is the shortest one. A cast from it cuts digits off, so the text becomes a longer decimal that is then rounded. NaN and infinity are no decimal, and fail. A 32-bit number becomes a 64-bit one first, because its own text is shorter.
pub(crate) fn float_to_decimal(result: DecimalType) -> Option<Vec<Piece>> {
    match result {
        DOUBLE => Some(filled(
            "CAST(round(accurateCast(toString(#), 'Nullable(Decimal(76, 30))'), 15) AS Nullable(Decimal(30, 15)))",
        )),
        SINGLE => Some(filled(
            "CAST(round(accurateCast(toString(toFloat64(#)), 'Nullable(Decimal(76, 30))'), 7) AS Nullable(Decimal(14, 7)))",
        )),
        _ => None,
    }
}

//! `float_to_decimal`: ClickHouse's SQL for a floating-point number as a decimal.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::DecimalType;
use sqlbabel_tree::writing::models::Piece;

/// The one type this was measured on, which is the one Databricks rounds in.
const MEASURED: DecimalType = DecimalType {
    precision: 30,
    scale: 15,
};

/// Its text of a number is the shortest one. A cast from it cuts digits off, so the text becomes a longer decimal that is then rounded. NaN and infinity are no decimal, and fail.
pub(crate) fn float_to_decimal(result: DecimalType) -> Option<Vec<Piece>> {
    (result == MEASURED).then(|| {
        filled(
            "CAST(round(accurateCast(toString(#), 'Nullable(Decimal(76, 30))'), 15) AS Nullable(Decimal(30, 15)))",
        )
    })
}

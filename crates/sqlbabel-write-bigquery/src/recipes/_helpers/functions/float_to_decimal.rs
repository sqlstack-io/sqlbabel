//! `float_to_decimal`: BigQuery's SQL for a floating-point number as a decimal.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::DecimalType;
use sqlbabel_tree::writing::models::Piece;

/// The one type this was measured on, which is the one Databricks rounds in.
const MEASURED: DecimalType = DecimalType {
    precision: 30,
    scale: 15,
};

/// None of its texts of a number is always the shortest. This rounds the exact number to 15 digits, then 16, then 17, and takes the first that reads back as the number. A BIGNUMERIC holds the exact number as far as the digits asked for go, and fails on NaN and infinity.
pub(crate) fn float_to_decimal(result: DecimalType) -> Option<Vec<Piece>> {
    (result == MEASURED).then(|| {
        filled(
            "(SELECT ROUND(CASE f WHEN CAST(ROUND(x, 14 - e) AS FLOAT64) THEN ROUND(x, 14 - e) WHEN CAST(ROUND(x, 15 - e, 'ROUND_HALF_EVEN') AS FLOAT64) THEN ROUND(x, 15 - e, 'ROUND_HALF_EVEN') ELSE ROUND(x, 16 - e, 'ROUND_HALF_EVEN') END, 15) FROM (SELECT # AS f, CAST(# AS BIGNUMERIC) AS x, CAST(FLOOR(LOG10(IF(# = 0, 1, ABS(#)))) AS INT64) AS e))",
        )
    })
}

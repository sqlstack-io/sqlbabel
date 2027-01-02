//! `float_to_decimal`: Snowflake's SQL for a floating-point number as a decimal.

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

/// None of its texts of a number is always the shortest. This rounds the exact number to 15 digits, then 16, then 17, and takes the first that reads back as the number. Of two texts as near, the shortest one ends in the even digit: 169039182716900.625 is .62. Below 1e-6 a NUMBER with more decimals is needed. The operand is named alone in the innermost SELECT, because Snowflake reads a name given beside it before a column of that name. For a 32-bit number a plain cast rounds the exact one, which gives the same.
pub(crate) fn float_to_decimal(result: DecimalType) -> Option<Vec<Piece>> {
    match result {
        DOUBLE => Some(filled(
            "(SELECT CAST(IFF(ABS(f) < 1e-6, ROUND(IFF(ROUND(y, 16)::FLOAT = f, ROUND(y, 16), y), 15), CASE f WHEN ROUND(x, 14 - e)::FLOAT THEN ROUND(x, 14 - e) WHEN ROUND(x, 15 - e, 'HALF_TO_EVEN')::FLOAT THEN ROUND(x, 15 - e, 'HALF_TO_EVEN') ELSE ROUND(x, 16 - e, 'HALF_TO_EVEN') END) AS NUMBER(30, 15)) FROM (SELECT f, CAST(f AS NUMBER(38, 22)) AS x, CAST(IFF(ABS(f) < 1e-6, f, 0) AS NUMBER(38, 37)) AS y, FLOOR(LOG(10, GREATEST(ABS(f), 1e-6)))::INT AS e FROM (SELECT # AS f)))",
        )),
        SINGLE => Some(filled("CAST(# AS NUMBER(14, 7))")),
        _ => None,
    }
}

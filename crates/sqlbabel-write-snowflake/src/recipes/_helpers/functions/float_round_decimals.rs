//! `float_round_decimals`: Snowflake's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::models::{DecimalsRule, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Its `ROUND` gives infinity when the product with a power of ten is too large, so a number without decimals is left as it is.
pub(crate) fn float_round_decimals(
    decimals: u8,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    (rule == DecimalsRule::NearestProduct && zero == ZeroSign::Dropped).then(|| {
        vec![
            Piece::Sql("CASE WHEN ABS("),
            Piece::Operand(0),
            Piece::Sql(") < 4503599627370496 THEN ROUND("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(") ELSE "),
            Piece::Operand(0),
            Piece::Sql(" END"),
        ]
    })
}

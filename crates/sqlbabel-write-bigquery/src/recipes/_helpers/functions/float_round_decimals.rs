//! `float_round_decimals`: BigQuery's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::models::{DecimalsRule, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// `ROUND` rounds the exact number, which is right where the product is a half, and everywhere else the product is rounded and divided again.
pub(crate) fn float_round_decimals(
    decimals: u8,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let pieces = match (rule, zero) {
        (DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("ROUND("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(")"),
        ],
        (DecimalsRule::Product, ZeroSign::Kept) => vec![
            Piece::Sql("IFNULL(IF(ABS(SAFE_MULTIPLY("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(10_u128.pow(decimals.into())),
            Piece::Sql(") - TRUNC(SAFE_MULTIPLY("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(10_u128.pow(decimals.into())),
            Piece::Sql("))) = 0.5, ROUND("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql("), SAFE_DIVIDE(ROUND(SAFE_MULTIPLY("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(10_u128.pow(decimals.into())),
            Piece::Sql(")), "),
            Piece::Number(10_u128.pow(decimals.into())),
            Piece::Sql(")), "),
            Piece::Operand(0),
            Piece::Sql(")"),
        ],
        _ => return None,
    };
    Some(pieces)
}

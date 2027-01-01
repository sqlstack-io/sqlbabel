//! `float_round_decimals`: Databricks's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::models::{DecimalsRule, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// A digit after the point for each decimal kept.
const ZEROS: &str = "000000000";

/// `FORMAT_NUMBER` rounds the exact number, halves to even. Half a last decimal is added to an exact half first, which makes it go away from zero. From 2 to the 52nd on every number is whole or has one binary decimal, and stays as it is.
pub(crate) fn float_round_decimals(
    decimals: u8,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let pieces = match (rule, zero) {
        (DecimalsRule::ShortestText, ZeroSign::Dropped) => vec![
            Piece::Sql("ROUND("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(")"),
        ],
        (DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("CASE WHEN ABS("),
            Piece::Operand(0),
            Piece::Sql(") < 4503599627370496 THEN CAST(FORMAT_NUMBER(CASE WHEN ABS("),
            Piece::Operand(0),
            Piece::Sql(" * "),
            Piece::Number(2_u128.pow(u32::from(decimals) + 1)),
            Piece::Sql(") % 2 = 1 THEN "),
            Piece::Operand(0),
            Piece::Sql(" + SIGN("),
            Piece::Operand(0),
            Piece::Sql(") * 5e-"),
            Piece::Number(u128::from(decimals) + 1),
            Piece::Sql(" ELSE "),
            Piece::Operand(0),
            Piece::Sql(" END, '0."),
            Piece::Sql(ZEROS.get(..decimals.into())?),
            Piece::Sql("') AS DOUBLE) ELSE "),
            Piece::Operand(0),
            Piece::Sql(" END"),
        ],
        _ => return None,
    };
    Some(pieces)
}

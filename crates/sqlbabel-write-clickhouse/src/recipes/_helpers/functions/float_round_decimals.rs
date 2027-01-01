//! `float_round_decimals`: ClickHouse's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::models::{DecimalsRule, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// `toDecimalString` rounds the exact number, halves away from zero, and fails past 60 digits. A decimal becomes text before it becomes floating point again, since its own conversion loses the last digit.
pub(crate) fn float_round_decimals(
    decimals: u8,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let pieces = match (rule, zero) {
        (DecimalsRule::ShortestText, ZeroSign::Dropped) => vec![
            Piece::Sql("ifNull(toFloat64(toString(round(toDecimal256OrNull(toString("),
            Piece::Operand(0),
            Piece::Sql("), 30), "),
            Piece::Number(decimals.into()),
            Piece::Sql("))), "),
            Piece::Operand(0),
            Piece::Sql(")"),
        ],
        (DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("if(abs("),
            Piece::Operand(0),
            Piece::Sql(") >= 4503599627370496, "),
            Piece::Operand(0),
            Piece::Sql(", toFloat64(toDecimalString("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Number(decimals.into()),
            Piece::Sql(")))"),
        ],
        _ => return None,
    };
    Some(pieces)
}

//! `float_round_decimals`: ClickHouse's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::models::{DecimalsRule, FloatWidth, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// `toDecimalString` rounds the exact number, halves away from zero, and fails past 60 digits. A decimal becomes text before it becomes floating point again, since its own conversion loses the last digit.
pub(crate) fn float_round_decimals(
    width: FloatWidth,
    decimals: u8,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let pieces = match (width, rule, zero) {
        (FloatWidth::Double, DecimalsRule::ShortestText, ZeroSign::Dropped) => vec![
            Piece::Sql("ifNull(toFloat64(toString(round(toDecimal256OrNull(toString("),
            Piece::Operand(0),
            Piece::Sql("), 30), "),
            Piece::Number(decimals.into()),
            Piece::Sql("))), "),
            Piece::Operand(0),
            Piece::Sql(")"),
        ],
        (FloatWidth::Double, DecimalsRule::Exact, ZeroSign::Kept) => vec![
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
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("toFloat32(if(abs("),
            Piece::Operand(0),
            Piece::Sql(") >= 8388608, "),
            Piece::Operand(0),
            Piece::Sql(", toFloat64(toDecimalString(toFloat64("),
            Piece::Operand(0),
            Piece::Sql("), "),
            Piece::Number(decimals.into()),
            Piece::Sql("))))"),
        ],
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Dropped) => vec![
            Piece::Sql("toFloat32(if(abs("),
            Piece::Operand(0),
            Piece::Sql(") >= 8388608, "),
            Piece::Operand(0),
            Piece::Sql(", toFloat64(toDecimalString(toFloat64("),
            Piece::Operand(0),
            Piece::Sql("), "),
            Piece::Number(decimals.into()),
            Piece::Sql("))) + 0)"),
        ],
        _ => return None,
    };
    Some(pieces)
}

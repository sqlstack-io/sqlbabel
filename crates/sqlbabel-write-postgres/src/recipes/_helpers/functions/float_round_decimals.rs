//! `float_round_decimals`: PostgreSQL's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::models::{DecimalsRule, FloatWidth, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// A number's text here is the shortest one, which a numeric holds whatever its size.
pub(crate) fn float_round_decimals(
    width: FloatWidth,
    decimals: u8,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let pieces = match (width, rule, zero) {
        (FloatWidth::Double, DecimalsRule::ShortestText, ZeroSign::Dropped) => vec![
            Piece::Sql("CAST(ROUND(CAST(CAST("),
            Piece::Operand(0),
            Piece::Sql(" AS text) AS numeric), "),
            Piece::Number(decimals.into()),
            Piece::Sql(") AS float8)"),
        ],
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Dropped) => vec![
            Piece::Sql("CAST(ROUND(CAST(CAST(CAST("),
            Piece::Operand(0),
            Piece::Sql(" AS float8) AS text) AS numeric), "),
            Piece::Number(decimals.into()),
            Piece::Sql(") AS real)"),
        ],
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("CAST(CASE WHEN ABS("),
            Piece::Operand(0),
            Piece::Sql(") < 5e-"),
            Piece::Number(u128::from(decimals) + 1),
            Piece::Sql(" THEN "),
            Piece::Operand(0),
            Piece::Sql(" * 0 ELSE CAST(ROUND(CAST(CAST(CAST("),
            Piece::Operand(0),
            Piece::Sql(" AS float8) AS text) AS numeric), "),
            Piece::Number(decimals.into()),
            Piece::Sql(") AS float8) END AS real)"),
        ],
        _ => return None,
    };
    Some(pieces)
}

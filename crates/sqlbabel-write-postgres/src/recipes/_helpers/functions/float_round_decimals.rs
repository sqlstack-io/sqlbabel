//! `float_round_decimals`: PostgreSQL's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::models::{DecimalsRule, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// A number's text here is the shortest one, which a numeric holds whatever its size.
pub(crate) fn float_round_decimals(
    decimals: u8,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let pieces = match (rule, zero) {
        (DecimalsRule::ShortestText, ZeroSign::Dropped) => vec![
            Piece::Sql("CAST(ROUND(CAST(CAST("),
            Piece::Operand(0),
            Piece::Sql(" AS text) AS numeric), "),
            Piece::Number(decimals.into()),
            Piece::Sql(") AS float8)"),
        ],
        _ => return None,
    };
    Some(pieces)
}

//! `whole_power`: ClickHouse's SQL for 2 or 10 to the power of a whole number, which stops at the largest number.

use sqlbabel_tree::operations::models::WholeType;
use sqlbabel_tree::writing::models::Piece;

/// The answer's type.
const ANSWER: WholeType = WholeType {
    bits: 64,
    signed: false,
};
/// The most bits its functions take.
const MOST_BITS: u16 = 64;

/// Its own functions stop there.
pub(crate) fn whole_power(base: u8, value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    if result != ANSWER || value.bits > MOST_BITS {
        return None;
    }
    let function = match base {
        2 => "intExp2(",
        10 => "intExp10(",
        _ => return None,
    };
    Some(vec![
        Piece::Sql(function),
        Piece::Operand(0),
        Piece::Sql(")"),
    ])
}

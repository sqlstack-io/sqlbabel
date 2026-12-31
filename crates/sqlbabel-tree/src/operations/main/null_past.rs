//! `null_past`: SQL that gives NULL for a whole number outside a type.

use crate::operations::models::WholeType;
use crate::writing::models::Piece;

/// The most bits a type tested here has.
const MOST_BITS: u16 = 64;

/// `answer` where `exact`, the same number in a type that holds it, is one that `result` holds, and NULL elsewhere. `None` for a type without a sign or with more than 64 bits.
#[must_use]
pub fn null_past(exact: Vec<Piece>, answer: Vec<Piece>, result: WholeType) -> Option<Vec<Piece>> {
    if !result.signed || result.bits > MOST_BITS {
        return None;
    }
    let past = 1_u128.checked_shl(u32::from(result.bits).checked_sub(1)?)?;
    let mut pieces = vec![Piece::Sql("CASE WHEN ")];
    pieces.extend(exact);
    pieces.extend([
        Piece::Sql(" BETWEEN -"),
        Piece::Number(past),
        Piece::Sql(" AND "),
        Piece::Number(past.checked_sub(1)?),
        Piece::Sql(" THEN "),
    ]);
    pieces.extend(answer);
    pieces.push(Piece::Sql(" END"));
    Some(pieces)
}

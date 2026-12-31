//! `whole_within`: SQL for a whole number that must fit a type, which reads the same on every warehouse but for its failure.

use crate::operations::models::WholeType;
use crate::writing::models::Piece;

/// The operand, or `failure` where `kind` does not hold it. `None` past 128 bits.
#[must_use]
pub fn whole_within(kind: WholeType, failure: Vec<Piece>) -> Option<Vec<Piece>> {
    let bits = kind.bits.checked_sub(u16::from(kind.signed))?;
    let unused = u128::BITS.checked_sub(bits.into())?;
    let highest = u128::MAX.checked_shr(unused)?;
    let mut pieces = vec![
        Piece::Sql("CASE WHEN "),
        Piece::Operand(0),
        Piece::Sql(" NOT BETWEEN "),
    ];
    if kind.signed {
        pieces.push(Piece::Sql("-"));
        pieces.push(Piece::Number(highest.checked_add(1)?));
    } else {
        pieces.push(Piece::Sql("0"));
    }
    pieces.extend([
        Piece::Sql(" AND "),
        Piece::Number(highest),
        Piece::Sql(" THEN "),
    ]);
    pieces.extend(failure);
    pieces.extend([Piece::Sql(" ELSE "), Piece::Operand(0), Piece::Sql(" END")]);
    Some(pieces)
}

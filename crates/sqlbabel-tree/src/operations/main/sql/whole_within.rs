//! `whole_within`: SQL for a whole number that must fit a type, which reads the same on every warehouse but for its failure.

use crate::operations::models::WholeType;
use crate::writing::models::Piece;

/// The operand, or `failure` where it is past an end of `kind`. Only the ends marked in `tested`, the smallest number and the largest, are looked at. `None` where an end past 128 bits is.
#[must_use]
pub fn whole_within(kind: WholeType, tested: [bool; 2], failure: Vec<Piece>) -> Option<Vec<Piece>> {
    if tested == [false, false] {
        return Some(vec![Piece::Operand(0)]);
    }
    let highest = || {
        let bits = kind.bits.checked_sub(u16::from(kind.signed))?;
        u128::MAX.checked_shr(u128::BITS.checked_sub(bits.into())?)
    };
    let lowest = || {
        if kind.signed {
            Some(vec![
                Piece::Sql("-"),
                Piece::Number(highest()?.checked_add(1)?),
            ])
        } else {
            Some(vec![Piece::Sql("0")])
        }
    };
    let mut pieces = vec![Piece::Sql("CASE WHEN "), Piece::Operand(0)];
    match tested {
        [true, true] => {
            pieces.push(Piece::Sql(" NOT BETWEEN "));
            pieces.extend(lowest()?);
            pieces.extend([Piece::Sql(" AND "), Piece::Number(highest()?)]);
        }
        [true, false] => {
            pieces.push(Piece::Sql(" < "));
            pieces.extend(lowest()?);
        }
        _ => pieces.extend([Piece::Sql(" > "), Piece::Number(highest()?)]),
    }
    pieces.push(Piece::Sql(" THEN "));
    pieces.extend(failure);
    pieces.extend([Piece::Sql(" ELSE "), Piece::Operand(0), Piece::Sql(" END")]);
    Some(pieces)
}

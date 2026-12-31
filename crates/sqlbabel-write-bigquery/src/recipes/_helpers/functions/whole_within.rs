//! `whole_within`: BigQuery's SQL for a whole number that must fit a type.

use sqlbabel_tree::operations::models::WholeType;
use sqlbabel_tree::writing::models::Piece;

/// The number, or a failure where `kind` does not hold it.
pub(crate) fn whole_within(kind: WholeType) -> Option<Vec<Piece>> {
    let bits = kind.bits.checked_sub(u16::from(kind.signed))?;
    let highest = 1_u128.checked_shl(bits.into())?.checked_sub(1)?;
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
        Piece::Sql(" THEN ERROR('number out of range') ELSE "),
        Piece::Operand(0),
        Piece::Sql(" END"),
    ]);
    Some(pieces)
}

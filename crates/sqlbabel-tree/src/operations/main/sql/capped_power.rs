//! `capped_power`: SQL for a whole power that stops at the largest number, which reads the same on every warehouse but for the power itself.

use crate::operations::models::WholeType;
use crate::writing::models::Piece;

/// 0 below zero, the largest number of `result` between the two texts of `largest` where the power is past it, and `power` otherwise. `None` for a signed result or a base that is not 2 or 10.
#[must_use]
pub fn capped_power(
    base: u8,
    result: WholeType,
    largest: [&'static str; 2],
    power: Vec<Piece>,
) -> Option<Vec<Piece>> {
    if result.signed || !matches!(base, 2 | 10) {
        return None;
    }
    let highest = u128::MAX.checked_shr(u128::BITS.checked_sub(result.bits.into())?)?;
    let [before, after] = largest;
    let mut pieces = vec![
        Piece::Sql("CASE WHEN "),
        Piece::Operand(0),
        Piece::Sql(" < 0 THEN 0 WHEN "),
        Piece::Operand(0),
        Piece::Sql(" > "),
        Piece::Number(highest.checked_ilog(base.into())?.into()),
        Piece::Sql(" THEN "),
        Piece::Sql(before),
        Piece::Number(highest),
        Piece::Sql(after),
        Piece::Sql(" ELSE "),
    ];
    pieces.extend(power);
    pieces.push(Piece::Sql(" END"));
    Some(pieces)
}

//! `step_sql`: a small number at a decimal place, as SQL.

use crate::operations::constants::ZEROS;
use crate::writing::models::Piece;

/// `leading` in the place `digits` after the point, or before it when below zero: 5 at 2 is `0.05`, and at -2 it is `500`. `None` when there are more places than a decimal has.
pub fn step_sql(leading: u8, digits: i8) -> Option<Vec<Piece>> {
    let places = usize::from(digits.unsigned_abs());
    if digits <= 0 {
        let power = 10_u128.checked_pow(digits.unsigned_abs().into())?;
        return Some(vec![Piece::Number(power.checked_mul(leading.into())?)]);
    }
    Some(vec![
        Piece::Sql("0."),
        Piece::Sql(ZEROS.get(1..places)?),
        Piece::Number(leading.into()),
    ])
}

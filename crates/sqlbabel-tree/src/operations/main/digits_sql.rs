//! `digits_sql`: the digits a rounding keeps, as SQL.

use crate::writing::models::Piece;

/// `digits`, with its sign.
pub fn digits_sql(digits: i8) -> Vec<Piece> {
    let number = Piece::Number(digits.unsigned_abs().into());
    if digits < 0 {
        vec![Piece::Sql("-"), number]
    } else {
        vec![number]
    }
}

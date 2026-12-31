//! `replaced_whole`: SQL that puts one whole number in the place of another, which reads the same on every warehouse.

use crate::writing::models::Piece;

/// `with` where the operand is `replaced`, and the operand itself otherwise.
#[must_use]
pub fn replaced_whole(replaced: i128, with: i128) -> Vec<Piece> {
    let mut pieces = vec![
        Piece::Sql("CASE WHEN "),
        Piece::Operand(0),
        Piece::Sql(" = "),
    ];
    pieces.extend(signed(replaced));
    pieces.push(Piece::Sql(" THEN "));
    pieces.extend(signed(with));
    pieces.extend([Piece::Sql(" ELSE "), Piece::Operand(0), Piece::Sql(" END")]);
    pieces
}

/// `number`, with its sign.
fn signed(number: i128) -> Vec<Piece> {
    let sign = if number < 0 { "-" } else { "" };
    vec![Piece::Sql(sign), Piece::Number(number.unsigned_abs())]
}

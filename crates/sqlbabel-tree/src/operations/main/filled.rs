//! `filled`: a one-operand recipe written as text.

use crate::writing::models::Piece;

/// `text` with the only operand in place of each `#`.
pub fn filled(text: &'static str) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    for (position, part) in text.split('#').enumerate() {
        if position > 0 {
            pieces.push(Piece::Operand(0));
        }
        if !part.is_empty() {
            pieces.push(Piece::Sql(part));
        }
    }
    pieces
}

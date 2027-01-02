//! `filled_numbers`: a recipe written as text, with numbers worked out from the operation in it.

use crate::operations::main::sql::filled::filled;
use crate::writing::models::Piece;

/// `text` with the first operand in place of each `#`, and the number at that position of `numbers` in place of each `{0}`, `{1}` and so on. `None` when there is no such number.
pub fn filled_numbers(text: &'static str, numbers: &[u128]) -> Option<Vec<Piece>> {
    let mut pieces: Vec<Piece> = Vec::new();
    for (place, part) in text.split(['{', '}']).enumerate() {
        if place % 2 == 0 {
            pieces.extend(filled(part));
        } else {
            let position = numbers
                .iter()
                .enumerate()
                .find(|(position, _)| position.to_string() == part);
            pieces.push(Piece::Number(*position?.1));
        }
    }
    Some(pieces)
}

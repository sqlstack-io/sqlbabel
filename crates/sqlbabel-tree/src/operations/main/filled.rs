//! `filled`: a recipe written as text.

use crate::writing::models::Piece;

/// `text` with the first operand in place of each `#`, and the second in place of each `@`.
pub fn filled(text: &'static str) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    for part in text.split_inclusive(['#', '@']) {
        let (words, operand) = match (part.strip_suffix('#'), part.strip_suffix('@')) {
            (Some(words), _) => (words, Some(0)),
            (_, Some(words)) => (words, Some(1)),
            _ => (part, None),
        };
        if !words.is_empty() {
            pieces.push(Piece::Sql(words));
        }
        pieces.extend(operand.map(Piece::Operand));
    }
    pieces
}

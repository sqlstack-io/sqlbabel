//! `own_names`: names a recipe gives its operands, which no operand may use already.

use crate::writing::models::Piece;

/// `pieces` with the lowest number after every name that keeps them all out of the operands' SQL, and no number where none is needed. A warehouse could otherwise read the name given here instead of a column, or a name given inside an operand, that is called the same. Letter case does not tell names apart.
pub(crate) fn with_own_names(pieces: Vec<Piece>, written: &[String]) -> Vec<Piece> {
    let names: Vec<&'static str> = pieces
        .iter()
        .filter_map(|piece| match piece {
            Piece::Name(name) => Some(*name),
            _ => None,
        })
        .collect();
    let written = written.concat().to_lowercase();
    let number = (0..).find(|number| are_free(&names, *number, &written));
    let Some(number @ 1..) = number else {
        return pieces;
    };
    pieces
        .into_iter()
        .flat_map(|piece| match piece {
            Piece::Name(_) => vec![piece, Piece::Number(number)],
            _ => vec![piece],
        })
        .collect()
}

/// Whether `written`, in small letters, has none of `names` with `number` after them. 0 stands for no number.
fn are_free(names: &[&str], number: u128, written: &str) -> bool {
    let number = if number == 0 {
        String::new()
    } else {
        number.to_string()
    };
    !names
        .iter()
        .any(|name| written.contains(&format!("{}{number}", name.to_lowercase())))
}

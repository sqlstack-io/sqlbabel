//! `with_names`: a recipe that uses names instead of its operands.

use crate::writing::models::Piece;

/// `recipe` with its first and second operand replaced by `names`.
pub fn with_names(recipe: Vec<Piece>, names: [&'static str; 2]) -> impl Iterator<Item = Piece> {
    let [first, second] = names;
    recipe.into_iter().map(move |piece| match piece {
        Piece::Operand(0) => Piece::Sql(first),
        Piece::Operand(_) => Piece::Sql(second),
        other => other,
    })
}

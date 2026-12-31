//! `both_sides`: a recipe in which BigQuery always works out both operands.

use sqlbabel_tree::operations::models::Operation;
use sqlbabel_tree::writing::models::Piece;

/// BigQuery answers an operation on a value it knows to be NULL without working out the other operand. It cannot see through an array, so each operand is put in one and taken out again.
pub fn both_sides(_: Operation, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    Some(
        recipe
            .into_iter()
            .flat_map(|piece| match piece {
                Piece::Operand(position) => vec![
                    Piece::Sql("["),
                    Piece::Operand(position),
                    Piece::Sql("][OFFSET(0)]"),
                ],
                other => vec![other],
            })
            .collect(),
    )
}

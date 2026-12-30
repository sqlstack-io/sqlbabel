//! `both_sides`: a recipe in which PostgreSQL always works out both operands.

use sqlbabel_tree::operations::models::Operation;
use sqlbabel_tree::writing::models::Piece;

/// PostgreSQL answers an operation on a value it knows to be NULL, as in a query over one written row, before it runs. It then never runs a sub-select in the other operand, which some recipes hold. It cannot see through a sub-select, so each operand is put in one.
pub fn both_sides(_: Operation, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    Some(
        recipe
            .into_iter()
            .flat_map(|piece| match piece {
                Piece::Operand(position) => vec![
                    Piece::Sql("(SELECT "),
                    Piece::Operand(position),
                    Piece::Sql(")"),
                ],
                other => vec![other],
            })
            .collect(),
    )
}

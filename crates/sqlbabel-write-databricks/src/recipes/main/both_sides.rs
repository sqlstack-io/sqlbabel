//! `both_sides`: a recipe in which Databricks always works out both operands.

use sqlbabel_tree::operations::models::Operation;
use sqlbabel_tree::writing::models::Piece;

/// Databricks can skip one operand when the other is NULL. A struct holds both before either is used.
pub fn both_sides(_: Operation, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    let mut pieces = vec![
        Piece::Sql("TRANSFORM(ARRAY(STRUCT("),
        Piece::Operand(0),
        Piece::Sql(" AS l, "),
        Piece::Operand(1),
        Piece::Sql(" AS r)), z -> "),
    ];
    pieces.extend(recipe.into_iter().map(|piece| match piece {
        Piece::Operand(0) => Piece::Sql("z.l"),
        Piece::Operand(_) => Piece::Sql("z.r"),
        other => other,
    }));
    pieces.push(Piece::Sql(")[0]"));
    Some(pieces)
}

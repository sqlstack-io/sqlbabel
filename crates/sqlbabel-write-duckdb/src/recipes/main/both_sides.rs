//! `both_sides`: a recipe in which DuckDB always works out both operands.

use sqlbabel_tree::operations::models::Operation;
use sqlbabel_tree::writing::models::Piece;

/// DuckDB skips the second operand of a block of rows in which the first is always NULL. A list holds both before either is used.
pub fn both_sides(_: Operation, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    let mut pieces = vec![
        Piece::Sql("list_transform([{l: "),
        Piece::Operand(0),
        Piece::Sql(", r: "),
        Piece::Operand(1),
        Piece::Sql("}], lambda z: "),
    ];
    pieces.extend(recipe.into_iter().map(|piece| match piece {
        Piece::Operand(0) => Piece::Sql("z.l"),
        Piece::Operand(_) => Piece::Sql("z.r"),
        other => other,
    }));
    pieces.push(Piece::Sql(")[1]"));
    Some(pieces)
}

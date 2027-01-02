//! `both_sides`: a recipe in which DuckDB always works out both operands.

use sqlbabel_tree::operations::models::{Nulls, Operation};
use sqlbabel_tree::writing::models::Piece;

/// DuckDB skips the second operand of a block of rows in which the first is always NULL. A list holds both before either is used. Without parentheses, `z.l` could be a column of a table called `z`. `GREATEST` and `LEAST` always work out both.
pub fn both_sides(operation: Operation, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    if let Operation::Extreme {
        nulls: Nulls::Skipped,
        ..
    } = operation
    {
        return Some(recipe);
    }
    if holds_both(&recipe) {
        return Some(recipe);
    }
    let mut pieces = vec![
        Piece::Sql("list_transform([{l: "),
        Piece::Operand(0),
        Piece::Sql(", r: "),
        Piece::Operand(1),
        Piece::Sql("}], lambda z: "),
    ];
    pieces.extend(recipe.into_iter().map(|piece| match piece {
        Piece::Operand(0) => Piece::Sql("(z).l"),
        Piece::Operand(_) => Piece::Sql("(z).r"),
        other => other,
    }));
    pieces.push(Piece::Sql(")[1]"));
    Some(pieces)
}

/// Whether the recipe opens with a list of its own that holds both operands, as the long divide does.
fn holds_both(recipe: &[Piece]) -> bool {
    matches!(recipe.first(), Some(Piece::Sql(text)) if text.trim_start_matches("list_transform(").starts_with("[{n: "))
}

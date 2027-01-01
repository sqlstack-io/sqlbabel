//! `both_sides`: a recipe in which PostgreSQL always works out both operands.

use sqlbabel_tree::operations::models::{Nulls, Operation};
use sqlbabel_tree::writing::models::Piece;

/// PostgreSQL answers an operation on a value it knows to be NULL, as in a query over one written row, before it runs. It then never runs a sub-select in the other operand, which some recipes hold. It cannot see through a sub-select, so each operand is put in one. `GREATEST` and `LEAST` always work out both, but the `CASE` that makes them NULL when either side is does not, so there one sub-select holds both first.
pub fn both_sides(operation: Operation, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    if let Operation::Extreme { nulls, .. } = operation {
        return Some(match nulls {
            Nulls::Skipped => recipe,
            _ => both_first(recipe),
        });
    }
    if matches!(recipe.first(), Some(Piece::Sql(text)) if text.starts_with("CASE WHEN ")) {
        return Some(both_first(recipe));
    }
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

fn both_first(recipe: Vec<Piece>) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("(SELECT ")];
    pieces.extend(recipe.into_iter().map(|piece| match piece {
        Piece::Operand(0) => Piece::Sql("l"),
        Piece::Operand(_) => Piece::Sql("r"),
        other => other,
    }));
    pieces.extend([
        Piece::Sql(" FROM (SELECT "),
        Piece::Operand(0),
        Piece::Sql(" AS l, "),
        Piece::Operand(1),
        Piece::Sql(" AS r OFFSET 0) z)"),
    ]);
    pieces
}

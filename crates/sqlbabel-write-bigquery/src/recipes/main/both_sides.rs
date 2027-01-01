//! `both_sides`: a recipe in which BigQuery always works out both operands.

use sqlbabel_tree::operations::models::{ExtremeOf, NanBeside, Nulls, Operation};
use sqlbabel_tree::writing::models::Piece;

/// BigQuery answers an operation on a value it knows to be NULL without working out the other operand. It cannot see through a row read out of an array, so one holds both before either is used. A greatest or least that skips NULL or NaN is read out of one already.
pub fn both_sides(operation: Operation, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    if let Operation::Extreme {
        nulls: Nulls::Skipped,
        ..
    }
    | Operation::Extreme {
        value: ExtremeOf::Float {
            nan: NanBeside::Skipped,
            ..
        },
        ..
    } = operation
    {
        return Some(recipe);
    }
    let mut pieces = vec![Piece::Sql("(SELECT ")];
    pieces.extend(recipe.into_iter().map(|piece| match piece {
        Piece::Operand(0) => Piece::Sql("l"),
        Piece::Operand(_) => Piece::Sql("r"),
        other => other,
    }));
    pieces.extend([
        Piece::Sql(" FROM UNNEST([STRUCT("),
        Piece::Operand(0),
        Piece::Sql(" AS l, "),
        Piece::Operand(1),
        Piece::Sql(" AS r)]))"),
    ]);
    Some(pieces)
}

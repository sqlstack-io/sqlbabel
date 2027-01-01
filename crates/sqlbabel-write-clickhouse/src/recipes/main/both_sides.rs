//! `both_sides`: a recipe in which ClickHouse always works out both operands.

use sqlbabel_tree::operations::models::{ExtremeOf, NanBeside, Nulls, Operation};
use sqlbabel_tree::writing::models::Piece;

/// ClickHouse's functions and operators always work out both. A greatest or least that first looks for NULL or NaN, and a whole-number divide or remainder that first looks for a NULL dividend, can stop at the first operand, so there a tuple holds both before either is used.
pub fn both_sides(operation: Operation, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    let (Operation::WholeDivide { .. }
    | Operation::Remainder { .. }
    | Operation::Extreme {
        nulls: Nulls::NullIfAny | Nulls::NullIfFirst | Nulls::NullIfSecond,
        ..
    }
    | Operation::Extreme {
        value: ExtremeOf::Float {
            nan: NanBeside::Wins,
            ..
        },
        ..
    }) = operation
    else {
        return Some(recipe);
    };
    let mut pieces = vec![Piece::Sql("arrayMap(z -> ")];
    pieces.extend(recipe.into_iter().map(|piece| match piece {
        Piece::Operand(0) => Piece::Sql("z.1"),
        Piece::Operand(_) => Piece::Sql("z.2"),
        other => other,
    }));
    pieces.extend([
        Piece::Sql(", [tuple("),
        Piece::Operand(0),
        Piece::Sql(", "),
        Piece::Operand(1),
        Piece::Sql(")])[1]"),
    ]);
    Some(pieces)
}

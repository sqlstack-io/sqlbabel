//! `both_sides`: a recipe in which Snowflake always works out both operands.

use sqlbabel_tree::operations::models::{DecimalType, Operation};
use sqlbabel_tree::writing::models::Piece;

/// Snowflake answers a multiply by a number it knows to be zero, and any operation on a column it knows to be all NULL, without working out the other operand. It cannot see through an array, so each operand is put in one and taken out again. `None` for operations that no exact divide can be an operand of.
pub fn both_sides(operation: Operation, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    let (left, right) = match operation {
        Operation::ExactDivide {
            dividend, divisor, ..
        } => (dividend, divisor),
        Operation::Arithmetic { left, right, .. } => (left, right),
        _ => return None,
    };
    Some(
        recipe
            .into_iter()
            .flat_map(|piece| match piece {
                Piece::Operand(0) => through_an_array(0, left),
                Piece::Operand(position) => through_an_array(position, right),
                other => vec![other],
            })
            .collect(),
    )
}

fn through_an_array(position: usize, kind: DecimalType) -> Vec<Piece> {
    vec![
        Piece::Sql("CAST(GET(ARRAY_CONSTRUCT("),
        Piece::Operand(position),
        Piece::Sql("), 0) AS NUMBER("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))"),
    ]
}

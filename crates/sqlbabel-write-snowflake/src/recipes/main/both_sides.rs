//! `both_sides`: a recipe in which Snowflake always works out both operands.

use sqlbabel_tree::operations::models::{
    DecimalType, ExtremeOf, FloatWidth, Nulls, NumberType, Operation,
};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::operators::whole_divide::stored;

/// Snowflake answers a decimal multiply by a number it knows to be zero, and any operation on a column it knows to be all NULL, without working out the other operand. It cannot see through an array, so each operand is put in one and taken out again, which keeps every digit and bit. The functions that skip NULL always work out both. `None` for operations that no divide can be an operand of.
pub fn both_sides(operation: Operation, recipe: Vec<Piece>) -> Option<Vec<Piece>> {
    let (left, right) = match operation {
        Operation::ExactDivide {
            dividend, divisor, ..
        } => (number(dividend), number(divisor)),
        Operation::Arithmetic { left, right, .. } => (number(left), number(right)),
        Operation::WholeArithmetic { left, right, .. } => (
            number(stored(NumberType::Whole(left))?),
            number(stored(NumberType::Whole(right))?),
        ),
        Operation::WholeDivide {
            dividend, divisor, ..
        }
        | Operation::Remainder {
            dividend, divisor, ..
        } => (number(stored(dividend)?), number(stored(divisor)?)),
        Operation::Extreme {
            nulls: Nulls::Skipped,
            ..
        } => return Some(recipe),
        Operation::Extreme {
            value: ExtremeOf::Exact { left, right, .. },
            ..
        } => (number(stored(left)?), number(stored(right)?)),
        Operation::Extreme {
            value:
                ExtremeOf::Float {
                    width: FloatWidth::Double,
                    ..
                },
            ..
        }
        | Operation::FloatArithmetic {
            width: FloatWidth::Double,
            ..
        }
        | Operation::FloatDivide {
            width: FloatWidth::Double,
            ..
        }
        | Operation::FloatRemainder { .. } => {
            (vec![Piece::Sql("FLOAT")], vec![Piece::Sql("FLOAT")])
        }
        _ => return None,
    };
    Some(
        recipe
            .into_iter()
            .flat_map(|piece| match piece {
                Piece::Operand(0) => through_an_array(0, &left),
                Piece::Operand(position) => through_an_array(position, &right),
                other => vec![other],
            })
            .collect(),
    )
}

fn through_an_array(position: usize, kind: &[Piece]) -> Vec<Piece> {
    let mut pieces = vec![
        Piece::Sql("CAST(GET(ARRAY_CONSTRUCT("),
        Piece::Operand(position),
        Piece::Sql("), 0) AS "),
    ];
    pieces.extend(kind);
    pieces.push(Piece::Sql(")"));
    pieces
}

fn number(kind: DecimalType) -> Vec<Piece> {
    vec![
        Piece::Sql("NUMBER("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql(")"),
    ]
}

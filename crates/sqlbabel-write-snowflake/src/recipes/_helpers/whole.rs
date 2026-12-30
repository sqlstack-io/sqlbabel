//! `whole`: Snowflake's SQL for whole numbers, which it holds as numbers without decimals.

use sqlbabel_tree::operations::main::exact_result::exact_result;
use sqlbabel_tree::operations::models::{DecimalType, Operator, WholeType};
use sqlbabel_tree::tree::models::ColumnType;
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::arithmetic::arithmetic;
use crate::recipes::main::column_type::column_type;

/// The same calculation on numbers without decimals. An answer whose own type has no equal here takes a number that holds every answer. `None` when that needs more than 38 digits.
pub(crate) fn whole_arithmetic(
    operator: Operator,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let (left, right) = (stored(left)?, stored(right)?);
    let result = match stored(result) {
        Some(result) => result,
        None => exact_result(operator, left, right)?,
    };
    arithmetic(operator, left, right, result)
}

/// The other sign. A wider answer needs no cast: a number without decimals is the same in any size.
pub(crate) fn whole_negate(value: WholeType) -> Option<Vec<Piece>> {
    stored(value)?;
    Some(vec![Piece::Sql("-"), Piece::Operand(0)])
}

/// A whole number as an exact decimal. One that already has that type is left alone.
pub(crate) fn whole_to_decimal(value: WholeType, result: DecimalType) -> Option<Vec<Piece>> {
    if stored(value)? == result {
        return Some(vec![Piece::Operand(0)]);
    }
    Some(vec![
        Piece::Sql("CAST("),
        Piece::Operand(0),
        Piece::Sql(" AS NUMBER("),
        Piece::Number(result.precision.into()),
        Piece::Sql(","),
        Piece::Number(result.scale.into()),
        Piece::Sql("))"),
    ])
}

fn stored(kind: WholeType) -> Option<DecimalType> {
    match column_type(kind)? {
        ColumnType::Decimal(decimal) => Some(decimal),
        ColumnType::Whole(_) | ColumnType::Other => None,
    }
}

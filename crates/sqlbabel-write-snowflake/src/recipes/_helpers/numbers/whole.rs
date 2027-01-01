//! `whole`: Snowflake's SQL for whole numbers, which it holds as numbers without decimals.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, Operator, Rounding, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::functions::round::round;
use crate::recipes::_helpers::operators::arithmetic::arithmetic;
use crate::recipes::main::column_type::column_type;

/// The most digits a Snowflake decimal holds.
const MAX_PRECISION: u8 = 38;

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

/// The size without its sign. A wider answer needs no cast: a number without decimals is the same in any size.
pub(crate) fn whole_absolute(value: WholeType) -> Option<Vec<Piece>> {
    stored(value)?;
    Some(filled("ABS(#)"))
}

/// Rounding to tens and up, as for a number without decimals. The answer never has more digits than the value's type.
pub(crate) fn whole_round(
    value: WholeType,
    digits: i8,
    rounding: Rounding,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let own = stored(value)?;
    if digits >= 0 {
        return Some(vec![Piece::Operand(0)]);
    }
    round(own, digits, rounding, stored(result).unwrap_or(own))
}

/// An exact number as a decimal that holds it. No decimal here has more than 38 digits, so a longer type is refused.
pub(crate) fn to_decimal(value: NumberType, result: DecimalType) -> Option<Vec<Piece>> {
    if result.precision > MAX_PRECISION {
        return None;
    }
    match value {
        NumberType::Whole(whole) => whole_to_decimal(whole, result),
        NumberType::Decimal(own) if own == result => Some(vec![Piece::Operand(0)]),
        NumberType::Decimal(_) => Some(as_number(vec![Piece::Operand(0)], result)),
    }
}

/// A whole number as an exact decimal. One that already has that type is left alone.
pub(crate) fn whole_to_decimal(value: WholeType, result: DecimalType) -> Option<Vec<Piece>> {
    if stored(value)? == result {
        return Some(vec![Piece::Operand(0)]);
    }
    Some(as_number(vec![Piece::Operand(0)], result))
}

pub(crate) fn as_number(value: Vec<Piece>, kind: DecimalType) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(" AS NUMBER("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))"),
    ]);
    pieces
}

fn stored(kind: WholeType) -> Option<DecimalType> {
    match column_type(kind)? {
        NumberType::Decimal(decimal) => Some(decimal),
        NumberType::Whole(_) => None,
    }
}

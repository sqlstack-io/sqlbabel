//! `round`: Snowflake's SQL for rounding a decimal.

use sqlbabel_tree::operations::main::digits_sql::digits_sql;
use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;

/// Snowflake has a function for each way of rounding. Digits past the value's own change nothing.
pub(crate) fn round(
    value: DecimalType,
    digits: i8,
    rounding: Rounding,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    if value.precision.max(result.precision) > MAX_PRECISION {
        return None;
    }
    let own = cast(vec![Piece::Operand(0)], value);
    if i16::from(digits) >= i16::from(value.scale) {
        return Some(cast(own, result));
    }
    let rounded = match rounding {
        Rounding::HalfAwayFromZero => called("ROUND(", own, digits, ")"),
        Rounding::HalfToEven => called("ROUND(", own, digits, ", 'HALF_TO_EVEN')"),
        Rounding::TowardZero => called("TRUNC(", own, digits, ")"),
        Rounding::Down => called("FLOOR(", own, digits, ")"),
        Rounding::Up => called("CEIL(", own, digits, ")"),
    };
    Some(cast(rounded, result))
}

/// `value` through a function that takes the digits to keep.
fn called(function: &'static str, value: Vec<Piece>, digits: i8, end: &'static str) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql(function)];
    pieces.extend(value);
    pieces.push(Piece::Sql(", "));
    pieces.extend(digits_sql(digits));
    pieces.push(Piece::Sql(end));
    pieces
}

/// `value` as an exact number of this type.
fn cast(value: Vec<Piece>, kind: DecimalType) -> Vec<Piece> {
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

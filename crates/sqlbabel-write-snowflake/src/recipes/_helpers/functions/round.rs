//! `round`: Snowflake's SQL for rounding a decimal.

use sqlbabel_tree::operations::main::sql::digits_sql::digits_sql;
use sqlbabel_tree::operations::models::{DecimalType, Operation, PastRounding, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;

/// A rounding of a decimal. One whose wrong numbers are asked for is Snowflake's own function alone.
pub(crate) fn round_decimal(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::Round {
        value,
        digits,
        rounding,
        result,
        past,
    } = operation
    else {
        return None;
    };
    match past {
        PastRounding::Error => round(value, digits, rounding, result),
        PastRounding::WrapsBeforeCut => Some(rounded(vec![Piece::Operand(0)], digits, rounding)),
        PastRounding::Wraps | PastRounding::MultipleBelow | PastRounding::Null => None,
    }
}

/// Snowflake has a function for each way of rounding. Digits past the value's own change nothing. A calculated number past 38 digits is stopped first, where that function could give a wrong one. `TRUNC` never does, and nor do `FLOOR` and `CEIL` of a number with decimals.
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
    let stays_right = match rounding {
        Rounding::TowardZero => true,
        Rounding::Down | Rounding::Up => value.scale > 0,
        Rounding::HalfAwayFromZero | Rounding::HalfToEven => false,
    };
    let own = if value.precision == MAX_PRECISION && !stays_right {
        cast(as_text(vec![Piece::Operand(0)]), value)
    } else {
        own
    };
    Some(cast(rounded(own, digits, rounding), result))
}

/// Snowflake's own function on `value`, which can give a wrong number, without an error, for one past 38 digits.
fn rounded(value: Vec<Piece>, digits: i8, rounding: Rounding) -> Vec<Piece> {
    match rounding {
        Rounding::HalfAwayFromZero => called("ROUND(", value, digits, ")"),
        Rounding::HalfToEven => called("ROUND(", value, digits, ", 'HALF_TO_EVEN')"),
        Rounding::TowardZero => called("TRUNC(", value, digits, ")"),
        Rounding::Down => called("FLOOR(", value, digits, ")"),
        Rounding::Up => called("CEIL(", value, digits, ")"),
    }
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

/// `value` as text. A calculated number can be past 38 digits while its type says 38, and Snowflake then rounds it to one of the other sign without an error. Reading it back from text fails instead.
fn as_text(value: Vec<Piece>) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.push(Piece::Sql(" AS VARCHAR)"));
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

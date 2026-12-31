//! `round`: ClickHouse's SQL for rounding a decimal.

use sqlbabel_tree::operations::main::sql::digits_sql::digits_sql;
use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 76;
/// The digits of 128 bits.
const NARROW_PRECISION: u8 = 38;

/// ClickHouse has a function for each way of rounding. Digits past the value's own change nothing. A calculated number can be past 38 digits while its type says 38, and in 128 bits it then rounds to one of the other sign without an error, so 38 digits are rounded in 256.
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
    let own = if value.precision == NARROW_PRECISION && rounding != Rounding::TowardZero {
        let wide = DecimalType {
            precision: MAX_PRECISION,
            scale: value.scale,
        };
        cast(vec![Piece::Operand(0)], wide)
    } else {
        own
    };
    Some(cast(rounded(own, digits, rounding), result))
}

/// ClickHouse's own function on `value`, which gives a wrong number, without an error, for a whole number its type does not hold.
pub(crate) fn rounded(value: Vec<Piece>, digits: i8, rounding: Rounding) -> Vec<Piece> {
    let function = match rounding {
        Rounding::HalfAwayFromZero => "round(",
        Rounding::HalfToEven => "roundBankers(",
        Rounding::TowardZero => "trunc(",
        Rounding::Down => "floor(",
        Rounding::Up => "ceiling(",
    };
    let mut pieces = vec![Piece::Sql(function)];
    pieces.extend(value);
    pieces.push(Piece::Sql(", "));
    pieces.extend(digits_sql(digits));
    pieces.push(Piece::Sql(")"));
    pieces
}

/// `value` as an exact number of this type.
fn cast(value: Vec<Piece>, kind: DecimalType) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(", 'Nullable(Decimal("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))')"),
    ]);
    pieces
}

//! `round`: Databricks's SQL for rounding a decimal.

use sqlbabel_tree::operations::main::sql::digits_sql::digits_sql;
use sqlbabel_tree::operations::models::{DecimalType, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;

/// Databricks has a function for each way of rounding but cutting off, which is down above zero and up below it. `SIGN` is there because a comparison with 0 drops the 38th decimal, so `v < 0` misses the smallest negative number. Digits past the value's own change nothing.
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
    Some(cast(rounded(own, digits, rounding), result))
}

/// `own`, a decimal or a whole number, rounded to fewer digits than it has.
pub(crate) fn rounded(own: Vec<Piece>, digits: i8, rounding: Rounding) -> Vec<Piece> {
    match rounding {
        Rounding::HalfAwayFromZero => called("ROUND(", own, digits),
        Rounding::HalfToEven => called("BROUND(", own, digits),
        Rounding::Down => called("FLOOR(", own, digits),
        Rounding::Up => called("CEIL(", own, digits),
        Rounding::TowardZero => joined([
            vec![Piece::Sql("TRANSFORM(ARRAY(")],
            own,
            vec![Piece::Sql("), v -> IF(SIGN(v) < 0, ")],
            called("CEIL(", vec![Piece::Sql("v")], digits),
            vec![Piece::Sql(", ")],
            called("FLOOR(", vec![Piece::Sql("v")], digits),
            vec![Piece::Sql("))[0]")],
        ]),
    }
}

/// `value` through a function that takes the digits to keep.
fn called(function: &'static str, value: Vec<Piece>, digits: i8) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql(function)];
    pieces.extend(value);
    pieces.push(Piece::Sql(", "));
    pieces.extend(digits_sql(digits));
    pieces.push(Piece::Sql(")"));
    pieces
}

/// Its parts in order.
fn joined<const N: usize>(parts: [Vec<Piece>; N]) -> Vec<Piece> {
    parts.into_iter().flatten().collect()
}

/// `value` as an exact number of this type.
fn cast(value: Vec<Piece>, kind: DecimalType) -> Vec<Piece> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.extend([
        Piece::Sql(" AS DECIMAL("),
        Piece::Number(kind.precision.into()),
        Piece::Sql(","),
        Piece::Number(kind.scale.into()),
        Piece::Sql("))"),
    ]);
    pieces
}

//! `float_round`: Databricks's SQL for rounding a floating-point number to a whole one.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// `FLOOR`, `CEIL` and a cast give a BIGINT, which is exact below 2 to the 52nd. Every larger number is whole already. Only `ROUND` and `BROUND` answer a 32-bit number in 32 bits.
pub(crate) fn float_round(
    width: FloatWidth,
    rounding: Rounding,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let text = match (rounding, zero) {
        (Rounding::HalfAwayFromZero, ZeroSign::Kept) => {
            "CASE WHEN ROUND(#) = 0 THEN # * 0 ELSE ROUND(#) END"
        }
        (Rounding::HalfAwayFromZero, ZeroSign::Dropped) => "ROUND(#)",
        (Rounding::HalfToEven, ZeroSign::Kept) => "RINT(#)",
        (Rounding::HalfToEven, ZeroSign::Dropped) => "BROUND(#)",
        (Rounding::TowardZero, ZeroSign::Kept) => {
            "CASE WHEN ABS(#) < 1 THEN # * 0 WHEN ABS(#) < 4503599627370496 THEN CAST(# AS BIGINT) ELSE # END"
        }
        (Rounding::TowardZero, ZeroSign::Dropped) => {
            "CASE WHEN ABS(#) < 4503599627370496 THEN CAST(# AS BIGINT) ELSE # END"
        }
        (Rounding::Down, ZeroSign::Kept) => {
            "CASE WHEN # = 0 OR ABS(#) >= 4503599627370496 THEN # ELSE FLOOR(#) END"
        }
        (Rounding::Down, ZeroSign::Dropped) => {
            "CASE WHEN ABS(#) < 4503599627370496 THEN FLOOR(#) ELSE # END"
        }
        (Rounding::Up, ZeroSign::Kept) => {
            "CASE WHEN # > -1 AND # <= 0 THEN # * 0 WHEN ABS(#) < 4503599627370496 THEN CEIL(#) ELSE # END"
        }
        (Rounding::Up, ZeroSign::Dropped) => {
            "CASE WHEN ABS(#) < 4503599627370496 THEN CEIL(#) ELSE # END"
        }
    };
    let mut pieces = filled(text);
    if width == FloatWidth::Single && !matches!(text, "ROUND(#)" | "BROUND(#)") {
        pieces.insert(0, Piece::Sql("CAST("));
        pieces.push(Piece::Sql(" AS FLOAT)"));
    }
    Some(pieces)
}

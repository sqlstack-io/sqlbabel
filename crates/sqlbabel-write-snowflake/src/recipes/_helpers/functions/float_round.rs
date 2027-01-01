//! `float_round`: Snowflake's SQL for rounding a floating-point number to a whole one.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Its functions give a zero without a sign. It has none that rounds halves to even, which is twice the half rounded away from zero. Only 64-bit numbers are written.
pub(crate) fn float_round(
    width: FloatWidth,
    rounding: Rounding,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    if width != FloatWidth::Double {
        return None;
    }
    let text = match (rounding, zero) {
        (Rounding::HalfAwayFromZero, ZeroSign::Kept) => {
            "CASE WHEN ROUND(#) = 0 THEN # * 0 ELSE ROUND(#) END"
        }
        (Rounding::HalfAwayFromZero, ZeroSign::Dropped) => "ROUND(#)",
        (Rounding::HalfToEven, ZeroSign::Kept) => {
            "CASE WHEN ABS(#) <= 0.5 THEN # * 0 WHEN ABS(# - TRUNC(#)) = 0.5 THEN 2 * ROUND(# / 2) ELSE ROUND(#) END"
        }
        (Rounding::HalfToEven, ZeroSign::Dropped) => {
            "CASE WHEN ABS(# - TRUNC(#)) = 0.5 THEN 2 * ROUND(# / 2) ELSE ROUND(#) END"
        }
        (Rounding::TowardZero, ZeroSign::Kept) => {
            "CASE WHEN TRUNC(#) = 0 THEN # * 0 ELSE TRUNC(#) END"
        }
        (Rounding::TowardZero, ZeroSign::Dropped) => "TRUNC(#)",
        (Rounding::Down, ZeroSign::Kept) => "CASE WHEN FLOOR(#) = 0 THEN # * 0 ELSE FLOOR(#) END",
        (Rounding::Down, ZeroSign::Dropped) => "FLOOR(#)",
        (Rounding::Up, ZeroSign::Kept) => "CASE WHEN CEIL(#) = 0 THEN # * 0 ELSE CEIL(#) END",
        (Rounding::Up, ZeroSign::Dropped) => "CEIL(#)",
    };
    Some(filled(text))
}

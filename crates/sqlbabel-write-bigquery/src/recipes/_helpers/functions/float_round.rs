//! `float_round`: BigQuery's SQL for rounding a floating-point number to a whole one.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Its functions keep the sign of zero, which adding 0 drops. It has none that rounds halves to even, which is twice the half rounded away from zero. Only 64-bit numbers are written.
pub(crate) fn float_round(
    width: FloatWidth,
    rounding: Rounding,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    if width != FloatWidth::Double {
        return None;
    }
    let text = match (rounding, zero) {
        (Rounding::HalfAwayFromZero, ZeroSign::Kept) => "ROUND(#)",
        (Rounding::HalfAwayFromZero, ZeroSign::Dropped) => "ROUND(#) + 0",
        (Rounding::HalfToEven, ZeroSign::Kept) => {
            "CASE WHEN ABS(# - TRUNC(#)) = 0.5 THEN 2 * ROUND(# / 2) ELSE ROUND(#) END"
        }
        (Rounding::HalfToEven, ZeroSign::Dropped) => {
            "CASE WHEN ABS(# - TRUNC(#)) = 0.5 THEN 2 * ROUND(# / 2) + 0 ELSE ROUND(#) + 0 END"
        }
        (Rounding::TowardZero, ZeroSign::Kept) => "TRUNC(#)",
        (Rounding::TowardZero, ZeroSign::Dropped) => "TRUNC(#) + 0",
        (Rounding::Down, ZeroSign::Kept) => "FLOOR(#)",
        (Rounding::Down, ZeroSign::Dropped) => "FLOOR(#) + 0",
        (Rounding::Up, ZeroSign::Kept) => "CEIL(#)",
        (Rounding::Up, ZeroSign::Dropped) => "CEIL(#) + 0",
    };
    Some(filled(text))
}

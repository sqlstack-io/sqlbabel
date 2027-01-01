//! `float_round`: DuckDB's SQL for rounding a floating-point number to a whole one.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Its functions keep the sign of zero, which adding 0 drops. Only 64-bit numbers are written.
pub(crate) fn float_round(
    width: FloatWidth,
    rounding: Rounding,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    if width != FloatWidth::Double {
        return None;
    }
    let text = match (rounding, zero) {
        (Rounding::HalfAwayFromZero, ZeroSign::Kept) => "round(#)",
        (Rounding::HalfAwayFromZero, ZeroSign::Dropped) => "round(#) + 0",
        (Rounding::HalfToEven, ZeroSign::Kept) => "round_even(#, 0)",
        (Rounding::HalfToEven, ZeroSign::Dropped) => "round_even(#, 0) + 0",
        (Rounding::TowardZero, ZeroSign::Kept) => "trunc(#)",
        (Rounding::TowardZero, ZeroSign::Dropped) => "trunc(#) + 0",
        (Rounding::Down, ZeroSign::Kept) => "floor(#)",
        (Rounding::Down, ZeroSign::Dropped) => "floor(#) + 0",
        (Rounding::Up, ZeroSign::Kept) => "ceil(#)",
        (Rounding::Up, ZeroSign::Dropped) => "ceil(#) + 0",
    };
    Some(filled(text))
}

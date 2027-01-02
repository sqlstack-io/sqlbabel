//! `float_round`: PostgreSQL's SQL for rounding a floating-point number to a whole one.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Its functions keep the sign of zero, which adding 0 drops. `ROUND` rounds halves to even, so halves away from zero go one further than the cut-off number. They answer a 32-bit number in 64 bits.
pub(crate) fn float_round(
    width: FloatWidth,
    rounding: Rounding,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let text = match (rounding, zero) {
        (Rounding::HalfAwayFromZero, ZeroSign::Kept) => {
            "CASE WHEN ABS(# - TRUNC(#)) = 0.5 THEN TRUNC(#) + SIGN(#) ELSE ROUND(#) END"
        }
        (Rounding::HalfAwayFromZero, ZeroSign::Dropped) => {
            "CASE WHEN ABS(# - TRUNC(#)) = 0.5 THEN TRUNC(#) + SIGN(#) ELSE ROUND(#) + 0 END"
        }
        (Rounding::HalfToEven, ZeroSign::Kept) => "ROUND(#)",
        (Rounding::HalfToEven, ZeroSign::Dropped) => "ROUND(#) + 0",
        (Rounding::TowardZero, ZeroSign::Kept) => "TRUNC(#)",
        (Rounding::TowardZero, ZeroSign::Dropped) => "TRUNC(#) + 0",
        (Rounding::Down, ZeroSign::Kept) => "FLOOR(#)",
        (Rounding::Down, ZeroSign::Dropped) => "FLOOR(#) + 0",
        (Rounding::Up, ZeroSign::Kept) => "CEIL(#)",
        (Rounding::Up, ZeroSign::Dropped) => "CEIL(#) + 0",
    };
    let mut pieces = filled(text);
    if width == FloatWidth::Single {
        pieces.insert(0, Piece::Sql("CAST("));
        pieces.push(Piece::Sql(" AS real)"));
    }
    Some(pieces)
}

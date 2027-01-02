//! `float_round`: ClickHouse's SQL for rounding a floating-point number to a whole one.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// Its functions keep the sign of zero, which adding 0 drops. `round` rounds halves to even, so halves away from zero go one further than the cut-off number. They answer a 32-bit number in 32 bits, and adding to one gives 64.
pub(crate) fn float_round(
    width: FloatWidth,
    rounding: Rounding,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    let text = match (rounding, zero) {
        (Rounding::HalfAwayFromZero, ZeroSign::Kept) => {
            "CASE WHEN ABS(# - trunc(#)) = 0.5 THEN trunc(#) + SIGN(#) ELSE round(#) END"
        }
        (Rounding::HalfAwayFromZero, ZeroSign::Dropped) => {
            "CASE WHEN ABS(# - trunc(#)) = 0.5 THEN trunc(#) + SIGN(#) ELSE round(#) + 0 END"
        }
        (Rounding::HalfToEven, ZeroSign::Kept) => "round(#)",
        (Rounding::HalfToEven, ZeroSign::Dropped) => "round(#) + 0",
        (Rounding::TowardZero, ZeroSign::Kept) => "trunc(#)",
        (Rounding::TowardZero, ZeroSign::Dropped) => "trunc(#) + 0",
        (Rounding::Down, ZeroSign::Kept) => "floor(#)",
        (Rounding::Down, ZeroSign::Dropped) => "floor(#) + 0",
        (Rounding::Up, ZeroSign::Kept) => "ceiling(#)",
        (Rounding::Up, ZeroSign::Dropped) => "ceiling(#) + 0",
    };
    let mut pieces = filled(text);
    if width == FloatWidth::Single
        && (zero == ZeroSign::Dropped || rounding == Rounding::HalfAwayFromZero)
    {
        pieces.insert(0, Piece::Sql("toFloat32("));
        pieces.push(Piece::Sql(")"));
    }
    Some(pieces)
}

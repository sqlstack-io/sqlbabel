//! `float_to_bigint`: ClickHouse's SQL for rounding a floating-point number into a 64-bit whole-number type.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{BigintEnds, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// NaN and numbers past the type are answered first where they are possible. `toInt64` also fails on the NaN or infinity that ClickHouse keeps under a NULL, and `accurateCastOrNull` does not. Only rounding down and up is written.
pub(crate) fn float_to_bigint(rounding: Rounding, ends: BigintEnds) -> Option<Vec<Piece>> {
    let text = match (rounding, ends) {
        (Rounding::Down, BigintEnds::Never) => "accurateCastOrNull(floor(#), 'Int64')",
        (Rounding::Down, BigintEnds::Possible) => {
            "multiIf(isNaN(#), 0, # >= 9223372036854775808, toInt64(9223372036854775807), # < -9223372036854775808, -9223372036854775808, accurateCastOrNull(floor(#), 'Int64'))"
        }
        (Rounding::Up, BigintEnds::Never) => "accurateCastOrNull(ceil(#), 'Int64')",
        (Rounding::Up, BigintEnds::Possible) => {
            "multiIf(isNaN(#), 0, # >= 9223372036854775808, toInt64(9223372036854775807), # < -9223372036854775808, -9223372036854775808, accurateCastOrNull(ceil(#), 'Int64'))"
        }
        _ => return None,
    };
    Some(filled(text))
}

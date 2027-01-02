//! `float_to_bigint`: BigQuery's SQL for rounding a floating-point number into a 64-bit whole-number type.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{BigintEnds, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// Its cast fails on NaN and past the type, so those are answered first where they are possible. Only rounding down and up is written.
pub(crate) fn float_to_bigint(rounding: Rounding, ends: BigintEnds) -> Option<Vec<Piece>> {
    let text = match (rounding, ends) {
        (Rounding::Down, BigintEnds::Never) => "CAST(FLOOR(#) AS INT64)",
        (Rounding::Down, BigintEnds::Possible) => {
            "CASE WHEN IS_NAN(#) THEN 0 WHEN # >= 9223372036854775808e0 THEN 9223372036854775807 WHEN # < -9223372036854775808e0 THEN -9223372036854775808 ELSE CAST(FLOOR(#) AS INT64) END"
        }
        (Rounding::Up, BigintEnds::Never) => "CAST(CEIL(#) AS INT64)",
        (Rounding::Up, BigintEnds::Possible) => {
            "CASE WHEN IS_NAN(#) THEN 0 WHEN # >= 9223372036854775808e0 THEN 9223372036854775807 WHEN # < -9223372036854775808e0 THEN -9223372036854775808 ELSE CAST(CEIL(#) AS INT64) END"
        }
        _ => return None,
    };
    Some(filled(text))
}

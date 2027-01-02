//! `float_to_bigint`: PostgreSQL's SQL for rounding a floating-point number into a 64-bit whole-number type.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{BigintEnds, Rounding};
use sqlbabel_tree::writing::models::Piece;

/// Its cast fails on NaN and past the type, so those are answered first where they are possible. NaN is above every number here. Only rounding down and up is written.
pub(crate) fn float_to_bigint(rounding: Rounding, ends: BigintEnds) -> Option<Vec<Piece>> {
    let text = match (rounding, ends) {
        (Rounding::Down, BigintEnds::Never) => "CAST(FLOOR(#) AS bigint)",
        (Rounding::Down, BigintEnds::Possible) => {
            "CASE WHEN # = 'NaN' THEN 0 WHEN # >= 9223372036854775808 THEN 9223372036854775807 WHEN # < -9223372036854775808 THEN '-9223372036854775808' ELSE CAST(FLOOR(#) AS bigint) END"
        }
        (Rounding::Up, BigintEnds::Never) => "CAST(CEIL(#) AS bigint)",
        (Rounding::Up, BigintEnds::Possible) => {
            "CASE WHEN # = 'NaN' THEN 0 WHEN # >= 9223372036854775808 THEN 9223372036854775807 WHEN # < -9223372036854775808 THEN '-9223372036854775808' ELSE CAST(CEIL(#) AS bigint) END"
        }
        _ => return None,
    };
    Some(filled(text))
}

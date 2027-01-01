//! `float_to_bigint`: Databricks's SQL for rounding a floating-point number into a 64-bit whole-number type.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::Rounding;
use sqlbabel_tree::writing::models::Piece;

/// `FLOOR` and `CEIL` do it themselves. Only rounding down and up is written.
pub(crate) fn float_to_bigint(rounding: Rounding) -> Option<Vec<Piece>> {
    let text = match rounding {
        Rounding::Down => "FLOOR(#)",
        Rounding::Up => "CEIL(#)",
        _ => return None,
    };
    Some(filled(text))
}

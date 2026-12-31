//! `float_check_sql`: a warehouse's own checks for NaN, infinity and finite numbers.

use crate::operations::main::filled::filled;
use crate::operations::models::{CheckedNull, FloatIs};
use crate::writing::models::Piece;

/// The one of `checks` that `is` asks for, which are for NaN, infinite and finite numbers and give NULL for NULL, with what `null` says of it.
pub fn float_check_sql(
    is: FloatIs,
    null: CheckedNull,
    [nan, infinite, finite]: [&'static str; 3],
) -> Vec<Piece> {
    let mut check = filled(match is {
        FloatIs::Nan => nan,
        FloatIs::Infinite => infinite,
        FloatIs::Finite => finite,
    });
    if null == CheckedNull::False {
        check.insert(0, Piece::Sql("COALESCE("));
        check.push(Piece::Sql(", FALSE)"));
    }
    check
}

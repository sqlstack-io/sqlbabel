//! `float_check`: PostgreSQL's SQL for whether a number is NaN, infinite or finite.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::models::{CheckedNull, FloatIs, Operation, WholeType};
use sqlbabel_tree::writing::models::Piece;

/// The type 1 and 0 are written in.
const DIGIT: WholeType = WholeType {
    bits: 8,
    signed: false,
};

/// A check, or true or false as 1 or 0. NaN equals NaN there and is the largest number. `None` for any other operation, and for a check for infinity that gives false for NULL, which no warehouse has.
pub(crate) fn float_check(operation: Operation) -> Option<Vec<Piece>> {
    let (is, null) = match operation {
        Operation::FloatCheck { is, null, .. } => (is, null),
        Operation::TruthAsNumber(DIGIT) => {
            return Some(filled("CAST(CAST(# AS INTEGER) AS SMALLINT)"));
        }
        _ => return None,
    };
    let check = match (is, null) {
        (FloatIs::Nan, CheckedNull::Null) => "# = 'NaN'",
        (FloatIs::Nan, CheckedNull::False) => "COALESCE(# = 'NaN', FALSE)",
        (FloatIs::Infinite, CheckedNull::Null) => "ABS(#) = 'Infinity'",
        (FloatIs::Finite, CheckedNull::Null) => "ABS(#) < 'Infinity'",
        (FloatIs::Infinite | FloatIs::Finite, CheckedNull::False) => return None,
    };
    Some(filled(check))
}

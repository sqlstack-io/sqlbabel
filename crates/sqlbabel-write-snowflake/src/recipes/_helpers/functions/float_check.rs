//! `float_check`: Snowflake's SQL for whether a number is NaN, infinite or finite.

use sqlbabel_tree::operations::main::filled::filled;
use sqlbabel_tree::operations::main::float_check_sql::float_check_sql;
use sqlbabel_tree::operations::models::{Operation, WholeType};
use sqlbabel_tree::writing::models::Piece;

/// The checks for NaN, an infinite number and a finite one. NaN equals NaN and is the largest number there.
const CHECKS: [&str; 3] = [
    "# = 'NaN'::FLOAT",
    "ABS(#) = 'inf'::FLOAT",
    "ABS(#) < 'inf'::FLOAT",
];
/// The type 1 and 0 are written in.
const DIGIT: WholeType = WholeType {
    bits: 8,
    signed: false,
};

/// A check, or true or false as 1 or 0. `None` for any other operation.
pub(crate) fn float_check(operation: Operation) -> Option<Vec<Piece>> {
    match operation {
        Operation::FloatCheck { is, null, .. } => Some(float_check_sql(is, null, CHECKS)),
        Operation::TruthAsNumber(DIGIT) => Some(filled("CAST(# AS NUMBER(3,0))")),
        _ => None,
    }
}

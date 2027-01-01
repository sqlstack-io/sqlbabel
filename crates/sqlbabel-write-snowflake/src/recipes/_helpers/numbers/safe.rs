//! `safe`: Snowflake's SQL for a whole-number answer that is NULL when it is too large.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::null_past::null_past;
use sqlbabel_tree::operations::models::{Operator, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::{whole_arithmetic, whole_negate};

/// Snowflake holds every answer of two numbers of up to 64 bits, so the answer is tested as it is.
pub(crate) fn safe_arithmetic(
    operator: Operator,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let answer = whole_arithmetic(operator, left, right, result)?;
    let exact = match operator {
        Operator::Add => "# + @",
        Operator::Subtract => "# - @",
        Operator::Multiply => "# * @",
    };
    null_past(filled(exact), answer, result)
}

/// The same for a minus sign.
pub(crate) fn safe_negate(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    null_past(filled("-#"), whole_negate(value)?, result)
}

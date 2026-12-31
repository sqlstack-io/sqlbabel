//! `safe`: PostgreSQL's SQL for a whole-number answer that is NULL when it is too large.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::null_past::null_past;
use sqlbabel_tree::operations::models::{Operator, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::{whole_arithmetic, whole_negate};

/// The answer is tested in NUMERIC, which holds all of them.
pub(crate) fn safe_arithmetic(
    operator: Operator,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let answer = whole_arithmetic(operator, left, right, result)?;
    let exact = match operator {
        Operator::Add => "CAST(# AS NUMERIC) + @",
        Operator::Subtract => "CAST(# AS NUMERIC) - @",
        Operator::Multiply => "CAST(# AS NUMERIC) * @",
    };
    null_past(filled(exact), answer, result)
}

/// The same for a minus sign.
pub(crate) fn safe_negate(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    null_past(
        filled("-CAST(# AS NUMERIC)"),
        whole_negate(value, result)?,
        result,
    )
}

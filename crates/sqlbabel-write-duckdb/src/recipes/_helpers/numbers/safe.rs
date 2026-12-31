//! `safe`: DuckDB's SQL for a whole-number answer that is NULL when it is too large.

use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::null_past::null_past;
use sqlbabel_tree::operations::models::{Operator, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::{whole_arithmetic, whole_negate};

/// The answer is tested in HUGEINT, which holds every one of two numbers of up to 64 bits. `TRY` would also hide a failure inside a side.
pub(crate) fn safe_arithmetic(
    operator: Operator,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let answer = whole_arithmetic(operator, left, right, result)?;
    let exact = match operator {
        Operator::Add => "CAST(# AS HUGEINT) + @",
        Operator::Subtract => "CAST(# AS HUGEINT) - @",
        Operator::Multiply => "CAST(# AS HUGEINT) * @",
    };
    null_past(filled(exact), answer, result)
}

/// The same for a minus sign.
pub(crate) fn safe_negate(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    null_past(
        filled("-CAST(# AS HUGEINT)"),
        whole_negate(value, result)?,
        result,
    )
}

//! `safe`: Databricks's SQL for a whole-number answer that is NULL when it is too large.

use sqlbabel_tree::operations::main::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::filled::filled;
use sqlbabel_tree::operations::main::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::null_past::null_past;
use sqlbabel_tree::operations::models::{NumberType, Operator, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::{whole_arithmetic, whole_negate};
use crate::recipes::main::column_type::column_type;

/// Databricks's own functions answer in the wider side's type. Another answer's type is tested, when Databricks's type holds every answer.
pub(crate) fn safe_arithmetic(
    operator: Operator,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let (NumberType::Whole(first), NumberType::Whole(second)) =
        (column_type(left)?, column_type(right)?)
    else {
        return None;
    };
    let own = if holds_whole(first, second) {
        first
    } else {
        second
    };
    if own == result {
        return Some(filled(match operator {
            Operator::Add => "try_add(#, @)",
            Operator::Subtract => "try_subtract(#, @)",
            Operator::Multiply => "try_multiply(#, @)",
        }));
    }
    if !holds_whole(own, exact_whole(operator, left, right)?) {
        return None;
    }
    let exact = match operator {
        Operator::Add => "# + @",
        Operator::Subtract => "# - @",
        Operator::Multiply => "# * @",
    };
    null_past(
        filled(exact),
        whole_arithmetic(operator, left, right, result)?,
        result,
    )
}

/// The same for a minus sign.
pub(crate) fn safe_negate(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    if value == result && column_type(value)? == NumberType::Whole(value) {
        return Some(filled("try_subtract(0, #)"));
    }
    null_past(filled("-#"), whole_negate(value, result)?, result)
}

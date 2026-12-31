//! `safe`: Databricks's SQL for a whole-number answer that is NULL when it is too large.

use sqlbabel_tree::operations::main::filled::filled;
use sqlbabel_tree::operations::main::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::null_past::null_past;
use sqlbabel_tree::operations::models::{NumberType, Operator, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::whole_negate;
use crate::recipes::main::column_type::column_type;

/// Databricks's own functions answer in the wider side's type. An answer of a smaller type is tested as well, where its column has that type.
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
    let answer = filled(match operator {
        Operator::Add => "try_add(#, @)",
        Operator::Subtract => "try_subtract(#, @)",
        Operator::Multiply => "try_multiply(#, @)",
    });
    if own == result {
        return Some(answer);
    }
    if column_type(result)? != NumberType::Whole(own) {
        return None;
    }
    null_past(answer.clone(), answer, result)
}

/// The same for a minus sign.
pub(crate) fn safe_negate(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    if value == result && column_type(value)? == NumberType::Whole(value) {
        return Some(filled("try_subtract(0, #)"));
    }
    null_past(filled("-#"), whole_negate(value, result)?, result)
}

//! `safe`: BigQuery's SQL for an exact answer that is NULL when it is too large.

use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::null_past::null_past;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, Operator, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::whole_negate;
use crate::recipes::_helpers::operators::arithmetic::own_type;
use crate::recipes::main::column_type::column_type;

/// BigQuery's own functions answer in INT64. An answer of a smaller type is tested as well, where its column has that type.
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
    let answer = own_function(operator);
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
        return Some(filled("SAFE_NEGATE(#)"));
    }
    null_past(filled("-#"), whole_negate(value, result)?, result)
}

/// The function that is the operator, but NULL for an answer too large.
pub(crate) fn own_function(operator: Operator) -> Vec<Piece> {
    filled(match operator {
        Operator::Add => "SAFE_ADD(#, @)",
        Operator::Subtract => "SAFE_SUBTRACT(#, @)",
        Operator::Multiply => "SAFE_MULTIPLY(#, @)",
    })
}

/// The same function between two decimals. `None` where its type is not the wanted one: it would give a number where the answer is NULL, or a cast around it would fail.
pub(crate) fn safe_decimals(
    operator: Operator,
    left: DecimalType,
    right: DecimalType,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    (own_type(left, right) == result).then(|| own_function(operator))
}

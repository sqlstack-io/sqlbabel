//! `safe`: Databricks's SQL for an exact answer that is NULL when it is too large.

use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::sql::filled::filled;
use sqlbabel_tree::operations::main::sql::null_past::null_past;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, Operator, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::whole_negate;
use crate::recipes::_helpers::operators::arithmetic::{MAX_PRECISION, arithmetic};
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
    let answer = own_function(operator);
    if own == result {
        return Some(answer);
    }
    if column_type(result)? != NumberType::Whole(own) {
        return None;
    }
    null_past(answer.clone(), answer, result)
}

/// The same for a minus sign. A plain 0 is an INT, which would hold the other sign of a smaller number.
pub(crate) fn safe_negate(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    if value == result && column_type(value)? == NumberType::Whole(value) {
        return Some(filled(match value.bits {
            8 => "try_subtract(0Y, #)",
            16 => "try_subtract(0S, #)",
            _ => "try_subtract(0, #)",
        }));
    }
    null_past(filled("-#"), whole_negate(value, result)?, result)
}

/// The function that is the operator, but NULL for an answer too large.
pub(crate) fn own_function(operator: Operator) -> Vec<Piece> {
    filled(match operator {
        Operator::Add => "try_add(#, @)",
        Operator::Subtract => "try_subtract(#, @)",
        Operator::Multiply => "try_multiply(#, @)",
    })
}

/// The same function between two decimals, where the operator on its own is right for an answer that fits. `None` where its type is not the wanted one: a cast around it would fail where the answer is NULL, and a wanted type past 38 digits has numbers it gives NULL for.
pub(crate) fn safe_decimals(
    operator: Operator,
    left: DecimalType,
    right: DecimalType,
    result: DecimalType,
) -> Option<Vec<Piece>> {
    if result.precision > MAX_PRECISION {
        return None;
    }
    let failing = arithmetic(operator, left, right, result)?;
    let is_own = matches!(
        failing.as_slice(),
        [Piece::Operand(0), Piece::Sql(_), Piece::Operand(1)]
    );
    is_own.then(|| own_function(operator))
}

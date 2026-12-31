//! `+`, `-` and `*` between two decimals, and a minus sign before one.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::models::{DecimalType, Operation, Operator, PastType, Steps};
use sqlbabel_tree::tree::models::{ColumnType, Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_negate, float_operation, is_float};
use crate::expressions::_helpers::operators::hidden::between;

/// The most digits a Snowflake number holds.
const MAX_PRECISION: u8 = 38;
/// The fewest digits before the point in the sum of two sides with different decimals.
const FEWEST_WHOLE: u8 = 3;
/// Decimals a multiply keeps when neither side has more.
const MULTIPLIED_SCALE: u8 = 12;

pub(crate) fn arithmetic(
    operator: Operator,
    (left, left_kind): (Node, ColumnType),
    (right, right_kind): (Node, ColumnType),
) -> Result<(Node, ColumnType), Unread> {
    if is_float(left_kind, right_kind) {
        return float_operation(Some(operator), (left, left_kind), (right, right_kind));
    }
    let (ColumnType::Decimal(left_type), ColumnType::Decimal(right_type)) = (left_kind, right_kind)
    else {
        return Err(Unread::UnsupportedTypes);
    };
    let result = answer_type(operator, left_type, right_type).ok_or(Unread::UnsupportedTypes)?;
    let node = between(
        Operation::Arithmetic {
            operator,
            left: left_type,
            right: right_type,
            result,
            steps: Steps::Exact,
        },
        left,
        right,
    );
    Ok((node, ColumnType::Decimal(result)))
}

pub(crate) fn negate((value, kind): (Node, ColumnType)) -> Result<(Node, ColumnType), Unread> {
    if let ColumnType::Float(width) = kind {
        return Ok(float_negate(value, width));
    }
    let ColumnType::Decimal(decimal) = kind else {
        return Err(Unread::UnsupportedTypes);
    };
    let node = Node::Operation {
        operation: Operation::Negate {
            value: decimal,
            past: PastType::Error,
        },
        operands: vec![value],
    };
    Ok((node, kind))
}

/// Every decimal, except that a multiply keeps no more than 12 or either side's, in at most 38 digits.
fn answer_type(operator: Operator, left: DecimalType, right: DecimalType) -> Option<DecimalType> {
    let exact = exact_result(operator, left, right)?;
    let scale = if operator == Operator::Multiply {
        exact
            .scale
            .min(left.scale.max(right.scale).max(MULTIPLIED_SCALE))
    } else {
        exact.scale
    };
    let whole = whole_digits(operator, left, right, exact);
    Some(DecimalType {
        precision: whole.checked_add(scale)?.min(MAX_PRECISION),
        scale,
    })
}

/// The digits before the point. An add or subtract that changes a side's decimals counts at least 3.
fn whole_digits(
    operator: Operator,
    left: DecimalType,
    right: DecimalType,
    exact: DecimalType,
) -> u8 {
    let whole = exact.precision.saturating_sub(exact.scale);
    if operator != Operator::Multiply && left.scale != right.scale {
        whole.max(FEWEST_WHOLE)
    } else {
        whole
    }
}

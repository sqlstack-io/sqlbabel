//! `+`, `-` and `*` between two decimals, and a minus sign before one.

use sqlbabel_tree::operations::main::exact_result::exact_result;
use sqlbabel_tree::operations::models::{DecimalType, Operation, Operator, Steps};
use sqlbabel_tree::tree::models::{ColumnType, Node, Unread};

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;
/// The most digits DuckDB multiplies in 64 bits. It stays in them when both sides fit, even if the answer may not.
const SMALL_PRECISION: u8 = 18;

pub(crate) fn arithmetic(
    operator: Operator,
    (left, left_kind): (Node, ColumnType),
    (right, right_kind): (Node, ColumnType),
) -> Result<(Node, ColumnType), Unread> {
    let (ColumnType::Decimal(left_type), ColumnType::Decimal(right_type)) = (left_kind, right_kind)
    else {
        return Err(Unread::UnsupportedTypes);
    };
    let result = answer_type(operator, left_type, right_type).ok_or(Unread::UnsupportedTypes)?;
    let node = Node::Operation {
        operation: Operation::Arithmetic {
            operator,
            left: left_type,
            right: right_type,
            result,
            steps: Steps::Exact,
        },
        operands: vec![left, right],
    };
    Ok((node, ColumnType::Decimal(result)))
}

pub(crate) fn negate((value, kind): (Node, ColumnType)) -> Result<(Node, ColumnType), Unread> {
    let ColumnType::Decimal(decimal) = kind else {
        return Err(Unread::UnsupportedTypes);
    };
    let node = Node::Operation {
        operation: Operation::Negate(decimal),
        operands: vec![value],
    };
    Ok((node, kind))
}

/// Every decimal, in at most 38 digits. DuckDB refuses a multiply with more than 38 decimals.
fn answer_type(operator: Operator, left: DecimalType, right: DecimalType) -> Option<DecimalType> {
    let exact = exact_result(operator, left, right)?;
    if exact.scale > MAX_PRECISION {
        return None;
    }
    let stays_small = operator == Operator::Multiply
        && left.precision.max(right.precision) <= SMALL_PRECISION
        && exact.scale < SMALL_PRECISION;
    let most = if stays_small {
        SMALL_PRECISION
    } else {
        MAX_PRECISION
    };
    Some(DecimalType {
        precision: exact.precision.min(most),
        scale: exact.scale,
    })
}

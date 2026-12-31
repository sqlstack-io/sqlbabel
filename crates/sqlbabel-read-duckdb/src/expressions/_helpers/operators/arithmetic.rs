//! `+`, `-` and `*` between two decimals, and a minus sign before one.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::models::{DecimalType, Operation, Operator, PastType, Steps};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_negate, float_operation, is_float};
use crate::expressions::_helpers::numbers::whole::{
    as_decimal, whole_arithmetic, whole_negate, whole_sides,
};
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// The most digits a DuckDB decimal holds.
const MAX_PRECISION: u8 = 38;
/// The most digits DuckDB multiplies in 64 bits. It stays in them when both sides fit, even if the answer may not.
const SMALL_PRECISION: u8 = 18;

pub(crate) fn arithmetic(
    operator: Operator,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    if is_float(Some(operator), left_kind, right_kind) {
        return float_operation(Some(operator), (left, left_kind), (right, right_kind));
    }
    if let Some((left_type, right_type)) = whole_sides(left_kind, right_kind) {
        return whole_arithmetic(operator, (left, left_type), (right, right_type));
    }
    if !matches!(left_kind, Kind::Decimal(_)) && !matches!(right_kind, Kind::Decimal(_)) {
        return Err(Unread::UnsupportedTypes);
    }
    let (left, left_type) = as_decimal((left, left_kind))?;
    let (right, right_type) = as_decimal((right, right_kind))?;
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
    Ok((node, Kind::Decimal(result)))
}

pub(crate) fn negate((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    if let Kind::Float(width) = kind {
        return Ok(float_negate(value, width));
    }
    if let Kind::Whole(whole) = kind {
        return Ok(whole_negate(value, whole));
    }
    let Kind::Decimal(decimal) = kind else {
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

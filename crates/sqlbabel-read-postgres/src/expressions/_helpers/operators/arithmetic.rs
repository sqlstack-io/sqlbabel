//! `+`, `-` and `*` between two decimals, and a minus sign before one.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::models::{Operation, Operator, PastType, Steps};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_negate, float_operation, is_float};
use crate::expressions::_helpers::numbers::whole::{
    beside_decimal, whole_arithmetic, whole_negate, whole_sides,
};
use crate::expressions::_helpers::operators::divide::decimal;
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// PostgreSQL keeps every digit, so no answer is too large.
pub(crate) fn arithmetic(
    operator: Operator,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    if is_float(left_kind, right_kind) {
        return float_operation(Some(operator), (left, left_kind), (right, right_kind));
    }
    if let Some((left_type, right_type)) = whole_sides(left_kind, right_kind) {
        return Ok(whole_arithmetic(
            operator,
            (left, left_type),
            (right, right_type),
        ));
    }
    let other = left_kind;
    let (left, left_kind) = beside_decimal((left, left_kind), right_kind)?;
    let (right, right_kind) = beside_decimal((right, right_kind), other)?;
    let (Some(left_type), Some(right_type)) = (
        decimal(left_kind, right_kind),
        decimal(right_kind, left_kind),
    ) else {
        return Err(Unread::UnsupportedTypes);
    };
    let result = exact_result(operator, left_type, right_type).ok_or(Unread::UnsupportedTypes)?;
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

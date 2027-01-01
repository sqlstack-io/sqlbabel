//! `+`, `-` and `*` between two decimals, and a minus sign before one.

use sqlbabel_tree::operations::main::exact::exact_result::exact_result;
use sqlbabel_tree::operations::models::{DecimalType, Operation, Operator, PastType, Steps};
use sqlbabel_tree::tree::main::shapes::regroups::regroups;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_arithmetic, float_negate, is_float};
use crate::expressions::_helpers::numbers::whole::{
    beside_decimal, whole_arithmetic, whole_negate, whole_sides,
};
use crate::expressions::_helpers::operators::divide::decimal;
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// The most digits a Databricks decimal holds.
const MAX_PRECISION: u8 = 38;
/// The decimals an answer past that many digits still keeps, when it has them.
const KEPT_SCALE: u8 = 6;

pub(crate) fn arithmetic(
    operator: Operator,
    (left, left_kind): (Node, Kind),
    (right, right_kind): (Node, Kind),
    past: PastType,
) -> Result<(Node, Kind), Unread> {
    if is_float(Some(operator), left_kind, right_kind) {
        return float_arithmetic(operator, (left, left_kind), (right, right_kind));
    }
    if let Some((left_type, right_type)) = whole_sides(left_kind, right_kind) {
        if regroups(operator, past, &[left.clone(), right.clone()]) {
            return Err(Unread::Unsupported);
        }
        return Ok(whole_arithmetic(
            operator,
            (left, left_type),
            (right, right_type),
            past,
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
    let result = answer_type(operator, left_type, right_type).ok_or(Unread::UnsupportedTypes)?;
    let node = between(
        Operation::Arithmetic {
            operator,
            left: left_type,
            right: right_type,
            result,
            steps: if past == PastType::Null {
                Steps::ExactOrNull
            } else {
                Steps::Exact
            },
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

/// Every decimal, with one more digit than a multiply needs. An answer past 38 digits gives up decimals.
fn answer_type(operator: Operator, left: DecimalType, right: DecimalType) -> Option<DecimalType> {
    let exact = exact_result(operator, left, right)?;
    let precision = exact
        .precision
        .checked_add(u8::from(operator == Operator::Multiply))?;
    if precision <= MAX_PRECISION {
        return Some(DecimalType {
            precision,
            scale: exact.scale,
        });
    }
    let whole = precision.checked_sub(exact.scale)?;
    Some(DecimalType {
        precision: MAX_PRECISION,
        scale: MAX_PRECISION
            .saturating_sub(whole)
            .max(exact.scale.min(KEPT_SCALE)),
    })
}

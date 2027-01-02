//! One number to the power of another.

use sqlbabel_tree::operations::models::{
    BelowZero, FloatWidth, OnePower, Operation, Operator, PastFloat, PowerLimit, PowerRules,
};
use sqlbabel_tree::tree::main::numbers::is_two::is_two;
use sqlbabel_tree::tree::models::{ColumnType as Kind, Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_arithmetic, to_float};
use crate::expressions::_helpers::operators::hidden::between;

/// It answers in 64-bit floating point. A column to the written power of 2 is the column times itself, once both are floating point: that was the same for every number tried.
pub(crate) fn power(
    (base, base_kind): (Node, Kind),
    (exponent, exponent_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
    let is_column = matches!(base, Node::Column(_));
    let (base, exponent) = (
        to_float(base, base_kind, width)?,
        to_float(exponent, exponent_kind, width)?,
    );
    if is_column && is_two(&exponent) {
        let side = (base, Kind::Float(width));
        return float_arithmetic(Operator::Multiply, side.clone(), side);
    }
    let rules = PowerRules {
        zero_to_negative: PowerLimit::Float,
        zero_to_minus_infinity: PowerLimit::Float,
        negative_to_fraction: BelowZero::Error,
        minus_infinity_to_fraction: PowerLimit::Error,
        negative_to_nan: BelowZero::Error,
        one: OnePower::One,
        past: PastFloat::InfinityOrZero,
        measured_max_ulps: 1,
        measured_max_ulps_near_one: 1,
    };
    Ok((
        between(Operation::Power(rules), base, exponent),
        Kind::Float(width),
    ))
}

/// `SQUARE`: a column times itself, once it is floating point. The square of a calculation is not read, because it would be written twice.
pub(crate) fn square((value, kind): (Node, Kind)) -> Result<(Node, Kind), Unread> {
    if !matches!(value, Node::Column(_)) {
        return Err(Unread::Unsupported);
    }
    let width = FloatWidth::Double;
    let side = (to_float(value, kind, width)?, Kind::Float(width));
    float_arithmetic(Operator::Multiply, side.clone(), side)
}

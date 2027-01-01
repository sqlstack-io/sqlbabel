//! One number to the power of another.

use sqlbabel_tree::operations::models::{
    BelowZero, FloatWidth, OnePower, Operation, Operator, PastFloat, PowerLimit, PowerRules,
};
use sqlbabel_tree::tree::main::numbers::is_two::is_two;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_arithmetic, is_long, to_float};
use crate::expressions::models::Kind;

/// It answers in 64-bit floating point, for every type it takes. It takes no whole number of more than 64 bits. A column to the written power of 2 is the column times itself, once both are floating point: that was the same for every number tried.
pub(crate) fn power(
    (base, base_kind): (Node, Kind),
    (exponent, exponent_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    if is_long(base_kind) || is_long(exponent_kind) {
        return Err(Unread::UnsupportedTypes);
    }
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
        negative_to_fraction: BelowZero::Nan,
        minus_infinity_to_fraction: PowerLimit::Float,
        negative_to_nan: BelowZero::Nan,
        one: OnePower::One,
        past: PastFloat::InfinityOrZero,
        measured_max_ulps: 2,
        measured_max_ulps_near_one: 89,
    };
    let node = Node::Operation {
        operation: Operation::Power(rules),
        operands: vec![base, exponent],
    };
    Ok((node, Kind::Float(width)))
}

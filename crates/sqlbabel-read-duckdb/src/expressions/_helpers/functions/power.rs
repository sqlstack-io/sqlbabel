//! One number to the power of another.

use sqlbabel_tree::operations::models::{
    BelowZero, FloatWidth, OnePower, Operation, PastFloat, PowerLimit, PowerRules,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// It answers in 64-bit floating point, for every type.
pub(crate) fn power(
    (base, base_kind): (Node, Kind),
    (exponent, exponent_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let width = FloatWidth::Double;
    let (base, exponent) = (
        to_float(base, base_kind, width)?,
        to_float(exponent, exponent_kind, width)?,
    );
    let rules = PowerRules {
        zero_to_negative: PowerLimit::Float,
        zero_to_minus_infinity: PowerLimit::Float,
        negative_to_fraction: BelowZero::Nan,
        minus_infinity_to_fraction: PowerLimit::Float,
        negative_to_nan: BelowZero::Nan,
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

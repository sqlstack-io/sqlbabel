//! One number to the power of another.

use sqlbabel_tree::operations::models::{
    BelowZero, FloatWidth, OnePower, Operation, PastFloat, PowerLimit, PowerRules,
};
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// It answers in 64-bit floating point, but in numeric when a side is one and neither is floating point. That is not read yet.
pub(crate) fn power(
    (base, base_kind): (Node, Kind),
    (exponent, exponent_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    let kinds = [base_kind, exponent_kind];
    let has_float = kinds.iter().any(|kind| matches!(kind, Kind::Float(_)));
    if !has_float && kinds.iter().any(|kind| matches!(kind, Kind::Decimal(_))) {
        return Err(Unread::UnsupportedTypes);
    }
    let width = FloatWidth::Double;
    let (base, exponent) = (
        to_float(base, base_kind, width)?,
        to_float(exponent, exponent_kind, width)?,
    );
    let rules = PowerRules {
        zero_to_negative: PowerLimit::Error,
        zero_to_minus_infinity: PowerLimit::Error,
        negative_to_fraction: BelowZero::Error,
        minus_infinity_to_fraction: PowerLimit::Error,
        negative_to_nan: BelowZero::Nan,
        one: OnePower::One,
        past: PastFloat::Error,
        measured_max_ulps: 1,
        measured_max_ulps_near_one: 1,
    };
    Ok((
        between(Operation::Power(rules), base, exponent),
        Kind::Float(width),
    ))
}

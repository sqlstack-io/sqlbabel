//! One number to the power of another.

use sqlbabel_tree::operations::main::exact::power_is_exact::power_is_exact;
use sqlbabel_tree::operations::models::{
    BelowZero, DecimalType, FloatWidth, OnePower, Operation, PastFloat, PowerLimit, PowerRules,
};
use sqlbabel_tree::tree::main::numbers::short_power::short_power;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::to_float;
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// The most decimals PostgreSQL may drop from a power that is read.
const MOST_DROPPED: u8 = 6;

/// It answers in 64-bit floating point, but in numeric when a side is one and neither is floating point.
pub(crate) fn power(
    (base, base_kind): (Node, Kind),
    (exponent, exponent_kind): (Node, Kind),
) -> Result<(Node, Kind), Unread> {
    if let Kind::Decimal(value) = base_kind
        && !matches!(exponent_kind, Kind::Float(_))
    {
        return decimal_power(base, value, &exponent);
    }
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

/// A numeric column to a power written as 2 to 4. PostgreSQL rounds it to fewer digits when it is long, and only within its own guard digits is that rounding known. No calculation around a power is read, because the decimals it is stored with are not those of its type.
fn decimal_power(base: Node, value: DecimalType, exponent: &Node) -> Result<(Node, Kind), Unread> {
    let times = short_power(exponent).ok_or(Unread::UnsupportedTypes)?;
    let dropped = times.saturating_sub(1).saturating_mul(value.scale);
    let is_known = power_is_exact(value, times) || dropped <= MOST_DROPPED;
    if !matches!(base, Node::Column(_)) || !is_known {
        return Err(Unread::UnsupportedTypes);
    }
    let node = Node::Operation {
        operation: Operation::DecimalPower {
            value,
            exponent: times,
        },
        operands: vec![base],
    };
    Ok((node, Kind::Other))
}

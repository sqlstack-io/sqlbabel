//! One number to the power of another.

use sqlbabel_tree::operations::models::{
    BelowZero, FloatWidth, OnePower, Operation, Operator, PastFloat, PowerLimit, PowerRules,
};
use sqlbabel_tree::tree::main::numbers::is_two::is_two;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_arithmetic, is_float, to_float};
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// It answers in 64-bit floating point, but in NUMERIC or BIGNUMERIC when a side is one and neither is floating point. That is not read yet. A column to the written power of 2 is the column times itself, once both are floating point: that was the same for every number tried. `SAFE.` makes each failure of its own NULL.
pub(crate) fn power(
    (base, base_kind): (Node, Kind),
    (exponent, exponent_kind): (Node, Kind),
    is_safe: bool,
) -> Result<(Node, Kind), Unread> {
    if !is_float(None, base_kind, exponent_kind) {
        return Err(Unread::UnsupportedTypes);
    }
    let width = FloatWidth::Double;
    let is_column = matches!(base, Node::Column(_));
    let (base, exponent) = (
        to_float(base, base_kind, width)?,
        to_float(exponent, exponent_kind, width)?,
    );
    let past = if is_safe {
        PastFloat::NullOrZero
    } else {
        PastFloat::ErrorOrZero
    };
    if is_column && is_two(&exponent) {
        let side = (base, Kind::Float(width));
        return float_arithmetic(Operator::Multiply, side.clone(), side, past);
    }
    let rules = PowerRules {
        zero_to_negative: if is_safe {
            PowerLimit::Null
        } else {
            PowerLimit::Error
        },
        zero_to_minus_infinity: PowerLimit::Float,
        negative_to_fraction: if is_safe {
            BelowZero::Null
        } else {
            BelowZero::Error
        },
        minus_infinity_to_fraction: PowerLimit::Float,
        negative_to_nan: BelowZero::Nan,
        one: OnePower::One,
        past,
        measured_max_ulps: 1,
        measured_max_ulps_near_one: 1,
    };
    Ok((
        between(Operation::Power(rules), base, exponent),
        Kind::Float(width),
    ))
}

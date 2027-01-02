//! One number to the power of another.

use sqlbabel_tree::operations::models::{
    BelowZero, DecimalType, FloatWidth, OnePower, Operation, Operator, PastFloat, PastType,
    PowerLimit, PowerRules,
};
use sqlbabel_tree::tree::main::numbers::exact_power::exact_power;
use sqlbabel_tree::tree::main::numbers::is_two::is_two;
use sqlbabel_tree::tree::main::numbers::short_power::short_power;
use sqlbabel_tree::tree::models::{Node, Unread};

use crate::expressions::_helpers::numbers::float::{float_arithmetic, is_float, to_float};
use crate::expressions::_helpers::operators::arithmetic::arithmetic;
use crate::expressions::_helpers::operators::divide::{NUMERIC, is_numeric};
use crate::expressions::_helpers::operators::hidden::between;
use crate::expressions::models::Kind;

/// The power that BigQuery multiplies for.
const SQUARE: u8 = 2;

/// The most digits before the point, times 1 less than the power, with which a higher power is exact: 9 digits for a cube.
const MOST_WHOLE: u8 = 18;

/// It answers in 64-bit floating point, but in NUMERIC or BIGNUMERIC when a side is one and neither is floating point. A column to the written power of 2 is the column times itself, once both are floating point: that was the same for every number tried. `SAFE.` makes each failure of its own NULL.
pub(crate) fn power(
    (base, base_kind): (Node, Kind),
    (exponent, exponent_kind): (Node, Kind),
    is_safe: bool,
) -> Result<(Node, Kind), Unread> {
    if let Kind::Decimal(value) = base_kind
        && !is_safe
        && !matches!(exponent_kind, Kind::Float(_))
    {
        return decimal_power(base, value, &exponent);
    }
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

/// A NUMERIC column to a power written as 2 to 4. BigQuery multiplies for a square. It works a higher power out in binary, with 94 digits after the point, so its last decimal can be wrong, with no error. The types have to prove that it is not.
fn decimal_power(base: Node, value: DecimalType, exponent: &Node) -> Result<(Node, Kind), Unread> {
    let times = short_power(exponent).ok_or(Unread::UnsupportedTypes)?;
    if !matches!(base, Node::Column(_)) || !is_numeric(value) {
        return Err(Unread::UnsupportedTypes);
    }
    if times == SQUARE {
        let side = (base, Kind::Decimal(value));
        return arithmetic(Operator::Multiply, side.clone(), side, PastType::Error);
    }
    let whole = value.precision.saturating_sub(value.scale);
    if times.saturating_mul(value.scale) > NUMERIC.scale
        || times.saturating_sub(1).saturating_mul(whole) > MOST_WHOLE
    {
        return Err(Unread::UnsupportedTypes);
    }
    let (node, result) = exact_power(&base, value, times).ok_or(Unread::UnsupportedTypes)?;
    Ok((node, Kind::Decimal(result)))
}

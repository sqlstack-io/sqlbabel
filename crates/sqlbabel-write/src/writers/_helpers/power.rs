//! `power`: which rules of a power never matter to its two sides, and where one is used.

use sqlbabel_tree::operations::models::{
    BelowZero, FloatSource, NumberType, OnePower, Operation, PowerLimit, PowerRules,
};
use sqlbabel_tree::tree::models::{Node, Value};
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::constants::NEAR_ONE;

/// Whether `node` is a power, or one that may hide a failure.
pub(crate) fn is_power(node: &Node) -> bool {
    match node {
        Node::Operation {
            operation: Operation::Power(_),
            ..
        } => true,
        Node::Operation {
            operation: Operation::MayHideFailure(_),
            operands,
        } => operands.iter().any(is_power),
        _ => false,
    }
}

/// Whether a power of `base` may be further off than the approved difference allows: on ClickHouse, for every base but a written number that is not close to 1.
pub(crate) fn may_be_far_off(rules: PowerRules, base: &Node, warehouse: Warehouse) -> bool {
    let has_clickhouse = warehouse == Warehouse::ClickHouse
        || rules.measured_max_ulps_near_one > rules.measured_max_ulps;
    let is_near_one = |value: f64| (value.abs() - 1.0).abs() <= NEAR_ONE;
    has_clickhouse && written(base).is_none_or(is_near_one)
}

/// Every way to say this power that gives the same answers on these two sides. A rule for a base or an exponent that a side can never be does not matter.
pub(crate) fn equal_powers(rules: PowerRules, base: &Node, exponent: &Node) -> Vec<Operation> {
    let (base_number, number) = (written(base), written(exponent));
    let above_zero = base_number.is_some_and(|value| value > 0.0);
    let not_below_zero = base_number.is_some_and(|value| value >= 0.0);
    let finite = number.is_some_and(f64::is_finite) || is_exact(exponent);
    let whole = number.is_some_and(|value| value.fract().abs() <= 0.0) || is_whole(exponent);
    let limits = [PowerLimit::Error, PowerLimit::Float];
    let below = [BelowZero::Error, BelowZero::Nan];
    let mut equal = vec![rules];
    if above_zero || number.is_some_and(|value| value >= 0.0) {
        equal = with(equal, limits, |rules, limit| rules.zero_to_negative = limit);
    }
    if above_zero || finite {
        equal = with(equal, limits, |rules, limit| {
            rules.zero_to_minus_infinity = limit;
        });
    }
    if not_below_zero || whole {
        equal = with(equal, below, |rules, rule| {
            rules.negative_to_fraction = rule
        });
    }
    if not_below_zero || whole || base_number.is_some() || is_exact(base) {
        equal = with(equal, limits, |rules, limit| {
            rules.minus_infinity_to_fraction = limit;
        });
    }
    if not_below_zero || finite {
        equal = with(equal, below, |rules, rule| rules.negative_to_nan = rule);
    }
    if finite {
        equal = with(equal, [OnePower::One, OnePower::Nan], |rules, one| {
            rules.one = one;
        });
    }
    equal.into_iter().map(Operation::Power).collect()
}

/// Each of `rules` with each of `choices`.
fn with<Choice: Copy>(
    rules: Vec<PowerRules>,
    choices: [Choice; 2],
    set: fn(&mut PowerRules, Choice),
) -> Vec<PowerRules> {
    rules
        .into_iter()
        .flat_map(|one| {
            choices.map(|choice| {
                let mut other = one;
                set(&mut other, choice);
                other
            })
        })
        .collect()
}

/// The number written in the query, in floating point. Only its sign, its size beside zero and whether it is whole are used, and rounding it once keeps them unless it is too long, so a long one is left out.
fn written(node: &Node) -> Option<f64> {
    const MOST_EXACT: u128 = 1 << 53;
    match node {
        Node::Value(Value::Integer(number)) => number.to_string().parse().ok(),
        Node::Value(Value::Decimal(number)) if number.unscaled.unsigned_abs() <= MOST_EXACT => {
            format!("{}e-{}", number.unscaled, number.scale)
                .parse()
                .ok()
        }
        Node::Value(Value::Double(number)) => Some(f64::from_bits(number.bits)),
        Node::Operation {
            operation: Operation::ToFloat { .. },
            operands,
        } => operands.first().and_then(written),
        _ => None,
    }
}

/// Whether `node` is made from an exact number, so it is finite.
fn is_exact(node: &Node) -> bool {
    matches!(
        node,
        Node::Operation {
            operation: Operation::ToFloat {
                value: FloatSource::Exact(_),
                ..
            },
            ..
        }
    )
}

/// Whether `node` is made from a type without decimals. Floating point has no fractions among numbers too long for it.
fn is_whole(node: &Node) -> bool {
    match node {
        Node::Operation {
            operation:
                Operation::ToFloat {
                    value: FloatSource::Exact(kind),
                    ..
                },
            ..
        } => match kind {
            NumberType::Whole(_) => true,
            NumberType::Decimal(decimal) => decimal.scale == 0,
        },
        _ => false,
    }
}

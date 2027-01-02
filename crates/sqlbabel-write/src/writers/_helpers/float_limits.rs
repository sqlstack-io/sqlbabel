//! `float_limits`: the shortest SQL for a floating-point operation, and the approved stand-in for its limits.

use std::num::FpCategory;

use sqlbabel_tree::operations::models::{
    BucketNan, BucketOf, DecimalsRule, FloatOnZero, FloatRemainderRule, FloatSource, FloatWidth,
    LengthOf, MathsFunction, MathsRules, NumberType, Operation, PastFloat, PastType, PowerRules,
    ToFloatRule, ZeroSign,
};
use sqlbabel_tree::tree::models::{Node, Value};
use sqlbabel_tree::writing::models::Piece;

use crate::writers::_helpers::power::equal_powers;
use crate::writers::constants::{FLOAT_LIMITS, LONG_DIGITS, ROUNDED_HALVES};
use crate::writers::models::KnownDifference;

/// Every way to say `operation` that gives the same answer on these operands. Limits do not matter to operands far inside them, nor to the sign of a column or a number. A written divisor that is not zero never meets the zero rule, and an exact dividend is never NaN, nor is an exact number beside bounds.
pub(crate) fn equal_operations(operation: Operation, operands: &[Node]) -> Vec<Operation> {
    if let [Node::Column(_) | Node::Value(_)] = operands {
        let pasts = [PastType::Wraps, PastType::Error];
        match operation {
            Operation::Negate { value, .. } => {
                return pasts.map(|past| Operation::Negate { value, past }).to_vec();
            }
            Operation::Absolute { value, result, .. } => {
                return pasts
                    .map(|past| Operation::Absolute {
                        value,
                        result,
                        past,
                    })
                    .to_vec();
            }
            _ => {}
        }
    }
    if let Operation::Bucket {
        of: BucketOf::Double(_),
        bounds,
        result,
    } = operation
        && operands.first().is_some_and(is_never_nan)
    {
        return [BucketNan::Null, BucketNan::Last]
            .map(|nan| Operation::Bucket {
                of: BucketOf::Double(nan),
                bounds,
                result,
            })
            .to_vec();
    }
    if let (Operation::Power(rules), [base, exponent]) = (operation, operands) {
        return equal_powers(rules, base, exponent);
    }
    let stays_inside = operands.iter().all(is_far_inside) && !grows_fast(operation);
    let limits = if stays_inside || never_past(operation) {
        with_all_limits(operation)
    } else {
        vec![operation]
    };
    limits
        .into_iter()
        .flat_map(|one| with_zero_rules(one, operands))
        .collect()
}

fn with_zero_rules(operation: Operation, operands: &[Node]) -> Vec<Operation> {
    let (
        Operation::FloatDivide { on_zero, .. } | Operation::FloatRemainder { on_zero, .. },
        [dividend, divisor],
    ) = (operation, operands)
    else {
        return vec![operation];
    };
    let rules = if is_written_and_not_zero(divisor) {
        vec![
            FloatOnZero::Error,
            FloatOnZero::ErrorUnlessNan,
            FloatOnZero::InfinityOrNan,
            on_zero,
        ]
    } else if matches!(on_zero, FloatOnZero::Error | FloatOnZero::ErrorUnlessNan)
        && is_never_nan(dividend)
    {
        vec![FloatOnZero::Error, FloatOnZero::ErrorUnlessNan]
    } else {
        vec![on_zero]
    };
    rules
        .into_iter()
        .map(|rule| {
            let mut other = operation;
            if let Operation::FloatDivide { on_zero, .. }
            | Operation::FloatRemainder { on_zero, .. } = &mut other
            {
                *on_zero = rule;
            }
            other
        })
        .collect()
}

/// The one of `operations` that `recipe` writes with the fewest pieces.
pub(crate) fn shortest(
    operations: &[Operation],
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<Operation> {
    operations
        .iter()
        .filter_map(|operation| Some((*operation, recipe(*operation)?.len())))
        .min_by_key(|(_, pieces)| *pieces)
        .map(|(operation, _)| operation)
}

/// One of `operations` with the limits `recipe` has for floating point.
pub(crate) fn other_limits(
    operations: &[Operation],
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<(Operation, KnownDifference)> {
    let others: Vec<Operation> = operations
        .iter()
        .flat_map(|operation| with_all_limits(*operation))
        .collect();
    shortest(&others, recipe).map(|other| (other, FLOAT_LIMITS))
}

/// ClickHouse's conversion of a long number with its digits rounded once, when `recipe` writes that.
pub(crate) fn rounded_once(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<(Operation, KnownDifference)> {
    let Operation::ToFloat {
        value,
        width,
        rule: ToFloatRule::LongDigitsThenDivide,
    } = operation
    else {
        return None;
    };
    let rule = match value {
        FloatSource::Exact(NumberType::Decimal(_)) => ToFloatRule::DigitsThenDivide,
        FloatSource::Exact(NumberType::Whole(_)) | FloatSource::Single | FloatSource::Double => {
            ToFloatRule::Nearest
        }
    };
    let other = Operation::ToFloat { value, width, rule };
    recipe(other).map(|_| (other, LONG_DIGITS))
}

/// A rounding to tens by the shortest text or the exact number, or one to decimals in the first way that `recipe` writes, the nearest to the others first.
pub(crate) fn rounded_elsewhere(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<(Operation, KnownDifference)> {
    if let Operation::FloatRoundTens {
        tens,
        rounding,
        rule: DecimalsRule::AnyText,
        zero,
    } = operation
    {
        return [DecimalsRule::ShortestText, DecimalsRule::Exact]
            .into_iter()
            .map(|rule| Operation::FloatRoundTens {
                tens,
                rounding,
                rule,
                zero,
            })
            .find(|other| recipe(*other).is_some())
            .map(|other| (other, ROUNDED_HALVES));
    }
    let Operation::FloatRoundDecimals {
        width,
        decimals,
        rounding,
        ..
    } = operation
    else {
        return None;
    };
    [
        (DecimalsRule::Exact, ZeroSign::Kept),
        (DecimalsRule::ShortestText, ZeroSign::Dropped),
        (DecimalsRule::Exact, ZeroSign::Dropped),
        (DecimalsRule::NearestProduct, ZeroSign::Dropped),
    ]
    .into_iter()
    .map(|(rule, zero)| Operation::FloatRoundDecimals {
        width,
        decimals,
        rounding,
        rule,
        zero,
    })
    .find(|other| recipe(*other).is_some())
    .map(|other| (other, ROUNDED_HALVES))
}

/// Whether every answer of `operation` that is not infinite or NaN is one that floating point holds.
fn never_past(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::Maths(MathsRules {
            function: MathsFunction::LogOfOnePlus(_) | MathsFunction::Secant,
            ..
        }) | Operation::ListLength {
            of: LengthOf::Largest,
            ..
        }
    )
}

/// Whether `operation` is too large for floating point even for a small operand: gamma from about 172 on, and 2 to the power of 1024.
fn grows_fast(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::Maths(MathsRules {
            function: MathsFunction::Gamma(_) | MathsFunction::PowerOfTwo,
            ..
        })
    )
}

/// Whether `operation` can give the largest number where the exact answer, just past it, is infinity. A long side does so only when both others are larger than any exact or 32-bit number.
pub(crate) fn can_stop_at_largest(operation: Operation, operands: &[Node]) -> bool {
    let is_long_side = matches!(
        operation,
        Operation::Maths(MathsRules {
            function: MathsFunction::LongSide,
            ..
        })
    );
    let is_converted = |node: &Node| {
        matches!(
            node,
            Node::Operation {
                operation: Operation::ToFloat { .. },
                ..
            }
        )
    };
    is_long_side && !operands.iter().any(is_converted)
}

/// `operation` with each of the limits, or on its own when it has none.
fn with_all_limits(operation: Operation) -> Vec<Operation> {
    [
        PastFloat::InfinityOrZero,
        PastFloat::ErrorOrZero,
        PastFloat::Error,
    ]
    .into_iter()
    .filter_map(|past| match operation {
        Operation::FloatArithmetic {
            operator, width, ..
        } => Some(Operation::FloatArithmetic {
            operator,
            width,
            past,
        }),
        Operation::FloatDivide { width, on_zero, .. } => Some(Operation::FloatDivide {
            width,
            on_zero,
            past,
        }),
        Operation::FloatRemainder {
            rule: FloatRemainderRule::Divided(_),
            on_zero,
        } => Some(Operation::FloatRemainder {
            rule: FloatRemainderRule::Divided(past),
            on_zero,
        }),
        Operation::FloatRemainder {
            rule: FloatRemainderRule::DividedPlusSize(_),
            on_zero,
        } => Some(Operation::FloatRemainder {
            rule: FloatRemainderRule::DividedPlusSize(past),
            on_zero,
        }),
        Operation::Power(rules) => Some(Operation::Power(PowerRules { past, ..rules })),
        Operation::Maths(rules) => Some(Operation::Maths(MathsRules { past, ..rules })),
        Operation::ListLength { of, nulls, .. } => Some(Operation::ListLength { of, past, nulls }),
        Operation::ListProduct { empty, nulls, .. } => {
            Some(Operation::ListProduct { empty, past, nulls })
        }
        _ => None,
    })
    .collect()
}

/// Whether `node` is a 64-bit number made from an exact one. Those are zero or between 1e-76 and 1e77, so one operation on two of them stays inside the limits.
pub(crate) fn is_far_inside(node: &Node) -> bool {
    matches!(
        node,
        Node::Operation {
            operation: Operation::ToFloat {
                value: FloatSource::Exact(_),
                width: FloatWidth::Double,
                ..
            },
            ..
        }
    )
}

/// Whether `node` is a number written in the query, other than zero, that is still not zero in floating point.
fn is_written_and_not_zero(node: &Node) -> bool {
    match node {
        Node::Value(Value::Integer(number)) => *number != 0,
        Node::Value(Value::Decimal(number)) => number.unscaled != 0,
        Node::Value(Value::Double(number)) => {
            f64::from_bits(number.bits).classify() != FpCategory::Zero
        }
        Node::Operation {
            operation:
                Operation::ToFloat {
                    value: FloatSource::Exact(_),
                    width: FloatWidth::Double,
                    ..
                }
                | Operation::ToFloat {
                    value: FloatSource::Exact(NumberType::Whole(_)),
                    ..
                },
            operands,
        } => operands.iter().all(is_written_and_not_zero),
        _ => false,
    }
}

/// Whether `node` is a number written in the query or made from an exact one.
fn is_never_nan(node: &Node) -> bool {
    matches!(
        node,
        Node::Value(Value::Integer(_) | Value::Decimal(_) | Value::Double(_))
            | Node::Operation {
                operation: Operation::ToFloat {
                    value: FloatSource::Exact(_),
                    ..
                },
                ..
            }
    )
}

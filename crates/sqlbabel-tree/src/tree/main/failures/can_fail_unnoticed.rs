//! `can_fail_unnoticed`: whether working a node out can fail in a way that another side may hide.

use crate::operations::models::{
    AtPole, AtZero, BelowZero, FloatOnZero, FloatRemainderRule, MathsFunction, OnZero, Operation,
    PowerLimit, RemainderFails,
};
use crate::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use crate::tree::models::Node;

/// Whether `node`, or anything inside it, is a square root that fails below zero, a power that fails on 0 or below zero, a maths function that fails where it has no value, a remainder that fails although it has an answer, or a divide that fails on zero and whose divisor is not a written number other than zero.
pub fn can_fail_unnoticed(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    let fails_on_zero = matches!(
        operation,
        Operation::ExactDivide {
            on_zero: OnZero::Error | OnZero::ErrorEvenIfDividendNull,
            ..
        } | Operation::WholeDivide {
            on_zero: OnZero::Error | OnZero::ErrorEvenIfDividendNull,
            ..
        } | Operation::Remainder {
            on_zero: OnZero::Error | OnZero::ErrorEvenIfDividendNull,
            ..
        } | Operation::FloatDivide {
            on_zero: FloatOnZero::Error | FloatOnZero::ErrorUnlessNan,
            ..
        } | Operation::FloatRemainder {
            on_zero: FloatOnZero::Error | FloatOnZero::ErrorUnlessNan,
            ..
        }
    );
    let fails_inside = match operation {
        Operation::SquareRoot(below_zero) | Operation::DecimalRoot { below_zero, .. } => {
            *below_zero == BelowZero::Error
        }
        Operation::Power(rules) => {
            rules.zero_to_negative == PowerLimit::Error
                || rules.negative_to_fraction == BelowZero::Error
        }
        Operation::Maths(rules) => matches!(
            rules.function,
            MathsFunction::Cosecant(AtZero::Error)
                | MathsFunction::Gamma(AtPole::Error)
                | MathsFunction::LogGamma(AtPole::Error)
        ),
        Operation::Remainder { fails, .. } => *fails == RemainderFails::SmallestOverMinusOne,
        Operation::FloatRemainder { rule, .. } => {
            matches!(rule, FloatRemainderRule::DividedPlusSize(_))
        }
        _ => false,
    };
    fails_inside
        || (fails_on_zero && !operands.get(1).is_some_and(is_nonzero_number))
        || operands.iter().any(can_fail_unnoticed)
}

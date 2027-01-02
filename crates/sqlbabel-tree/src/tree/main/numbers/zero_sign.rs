//! `zero_sign`: where BigQuery can lose the sign of a zero, and where that sign can change another number.

use crate::operations::models::{
    AtPole, AtZero, FloatOnZero, MathsFunction, MathsRules, Operation, Operator, PowerLimit,
    PowerRules, ZeroSign,
};
use crate::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use crate::tree::models::{Node, Value};

/// Whether BigQuery can give a zero answer of `operation` the other sign. It was seen where a column repeats its values and the zeros have both signs: all of them then come back with one.
#[must_use]
pub fn loses_zero_sign(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::FloatArithmetic {
            operator: Operator::Multiply,
            ..
        } | Operation::FloatDivide { .. }
            | Operation::FloatNegate(_)
            | Operation::FloatRound {
                zero: ZeroSign::Kept,
                ..
            }
            | Operation::FloatRoundDecimals {
                zero: ZeroSign::Kept,
                ..
            }
    )
}

/// Whether the sign of a zero at `position` among `operands` can change an answer that is not zero. Only an infinity takes the sign of a zero, so only an operation that gives one there can.
#[must_use]
pub fn shows_zero_sign(operation: Operation, operands: &[Node], position: usize) -> bool {
    match operation {
        Operation::FloatDivide {
            on_zero: FloatOnZero::InfinityOrNan,
            ..
        } => position == 1,
        Operation::Power(PowerRules {
            zero_to_negative: PowerLimit::Float,
            ..
        }) => position == 0 && operands.get(1).is_none_or(can_be_odd_below_zero),
        Operation::Maths(MathsRules {
            function:
                MathsFunction::Cosecant(AtZero::Infinity) | MathsFunction::Gamma(AtPole::Float),
            ..
        }) => true,
        _ => false,
    }
}

/// Whether `operation` gives the same answer for both zeros at any of its sides: without a sign, or with 0 added.
#[must_use]
pub fn clears_zero_sign(operation: Operation, operands: &[Node]) -> bool {
    match operation {
        Operation::FloatAbsolute(_)
        | Operation::FloatRound {
            zero: ZeroSign::Dropped,
            ..
        }
        | Operation::FloatRoundDecimals {
            zero: ZeroSign::Dropped,
            ..
        }
        | Operation::FloatSign {
            zero: ZeroSign::Dropped,
            ..
        } => true,
        Operation::FloatArithmetic {
            operator: Operator::Add,
            ..
        } => operands
            .iter()
            .any(|side| is_nonzero_number(side) || is_plain_zero(side)),
        _ => false,
    }
}

/// Whether `node` is a written 0 without a minus sign. Adding -0 keeps the other side's sign.
fn is_plain_zero(node: &Node) -> bool {
    match node {
        Node::Value(Value::Integer(number)) => *number == 0,
        Node::Value(Value::Decimal(number)) => number.unscaled == 0,
        Node::Value(Value::Double(number)) => number.bits == 0,
        Node::Operation {
            operation: Operation::ToFloat { .. },
            operands,
        } => operands.iter().all(is_plain_zero),
        _ => false,
    }
}

/// Whether an exponent can be a finite odd number below zero. Only a written whole number is known not to be.
fn can_be_odd_below_zero(node: &Node) -> bool {
    match node {
        Node::Value(Value::Integer(number)) => *number < 0 && number % 2 != 0,
        Node::Operation {
            operation: Operation::ToFloat { .. },
            operands,
        } => operands.iter().any(can_be_odd_below_zero),
        _ => true,
    }
}

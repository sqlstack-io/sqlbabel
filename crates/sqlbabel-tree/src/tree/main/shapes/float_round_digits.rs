//! `float_round_digits`: a 64-bit floating-point number rounded with digits, as `ClickHouse` and `DuckDB` do it.

use crate::operations::models::{
    FloatOnZero, FloatWidth, Operation, Operator, PastFloat, Replaces, Rounding, WorkedOut,
    ZeroSign,
};
use crate::tree::models::{DoubleConstant, Node, Value};

/// Multiplies by a power of ten, rounds to a whole number and divides, or divides first for tens. Zero keeps its sign, and a step that is too large gives back `value` itself.
#[must_use]
pub fn float_round_digits(value: Node, digits: i8, rounding: Rounding) -> Node {
    let width = FloatWidth::Double;
    let past = PastFloat::InfinityOrZero;
    let power = Node::Value(Value::Double(DoubleConstant {
        bits: 10_f64.powi(digits.unsigned_abs().into()).to_bits(),
    }));
    let multiply = Operation::FloatArithmetic {
        operator: Operator::Multiply,
        width,
        past,
    };
    let divide = Operation::FloatDivide {
        width,
        on_zero: FloatOnZero::InfinityOrNan,
        past,
    };
    let (first, last) = if digits > 0 {
        (multiply, divide)
    } else {
        (divide, multiply)
    };
    let scaled = Node::Operation {
        operation: first,
        operands: vec![value.clone(), power.clone()],
    };
    let whole = Node::Operation {
        operation: Operation::FloatRound {
            width,
            rounding,
            zero: ZeroSign::Kept,
        },
        operands: vec![scaled],
    };
    let rounded = Node::Operation {
        operation: last,
        operands: vec![whole, power],
    };
    Node::Operation {
        operation: Operation::FloatReplace {
            width,
            replaces: Replaces::NotFiniteOrNull,
            worked_out: WorkedOut::Always,
        },
        operands: vec![rounded, value],
    }
}

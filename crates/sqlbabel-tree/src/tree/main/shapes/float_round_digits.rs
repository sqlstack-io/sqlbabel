//! `float_round_digits`: a floating-point number rounded with digits, as `ClickHouse` and `DuckDB` do it.

use crate::operations::models::{
    FloatOnZero, FloatSource, FloatWidth, NumberType, Operation, Operator, PastFloat, Replaces,
    Rounding, ToFloatRule, WholeType, WorkedOut, ZeroSign,
};
use crate::tree::models::{DoubleConstant, Node, Value};

/// Multiplies by a power of ten, rounds to a whole number and divides, or divides first for tens, each in `width`. A step that is too large gives back `value` itself. Up to 9 digits either way the power is exact in 32 bits too.
#[must_use]
pub fn float_round_digits(
    (value, width): (Node, FloatWidth),
    digits: i8,
    rounding: Rounding,
    zero: ZeroSign,
) -> Node {
    let past = PastFloat::InfinityOrZero;
    let power = match width {
        FloatWidth::Double => Node::Value(Value::Double(DoubleConstant {
            bits: 10_f64.powi(digits.unsigned_abs().into()).to_bits(),
        })),
        FloatWidth::Single => Node::Operation {
            operation: Operation::ToFloat {
                value: FloatSource::Exact(NumberType::Whole(WholeType {
                    bits: 32,
                    signed: true,
                })),
                width,
                rule: ToFloatRule::Nearest,
            },
            operands: vec![Node::Value(Value::Integer(
                10_i64.pow(digits.unsigned_abs().into()),
            ))],
        },
    };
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
            zero,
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

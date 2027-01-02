//! `single_round_digits`: a 32-bit floating-point number rounded with digits, as `Databricks` and `DuckDB` do it.

use crate::operations::models::{
    FloatSource, FloatWidth, Operation, Rounding, ToFloatRule, ZeroSign,
};
use crate::tree::main::shapes::float_round_digits::float_round_digits;
use crate::tree::models::Node;

/// Rounds the exact number, and the answer once to 32 bits. Up to 9 digits either way, working in 64 bits loses nothing that the answer shows.
#[must_use]
pub fn single_round_digits(value: Node, digits: i8, rounding: Rounding, zero: ZeroSign) -> Node {
    let in_width = |value: FloatSource, width: FloatWidth, node: Node| Node::Operation {
        operation: Operation::ToFloat {
            value,
            width,
            rule: ToFloatRule::Nearest,
        },
        operands: vec![node],
    };
    let wide = in_width(FloatSource::Single, FloatWidth::Double, value);
    let rounded = float_round_digits((wide, FloatWidth::Double), digits, rounding, zero);
    in_width(FloatSource::Double, FloatWidth::Single, rounded)
}

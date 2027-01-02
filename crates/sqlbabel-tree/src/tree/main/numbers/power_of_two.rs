//! `power_of_two`: the exponent of a divisor that is a power of two.

use crate::operations::models::{FloatSource, FloatWidth, Operation, ToFloatRule};
use crate::tree::constants::{EXPONENT_BIAS, FRACTION_BITS, LEAST_EXPONENT};
use crate::tree::models::{Node, Value};

/// The exponent, when `node` is a number written in the query that is 2 to a whole power once its sign is dropped and it is rounded to the width it is used in. It is told from the number's bits. `None` for every other node, and for a number rounded in any way but to the nearest.
#[must_use]
pub fn power_of_two(node: &Node) -> Option<i16> {
    let bits = match node {
        Node::Value(Value::Double(number)) => number.bits,
        Node::Operation {
            operation:
                Operation::ToFloat {
                    value: FloatSource::Exact(_),
                    width,
                    rule: ToFloatRule::Nearest,
                },
            operands,
        } => match operands.as_slice() {
            [Node::Value(Value::Integer(number))] => nearest(&number.to_string(), *width)?,
            [Node::Value(Value::Decimal(number))] => {
                nearest(&format!("{}e-{}", number.unscaled, number.scale), *width)?
            }
            _ => return None,
        },
        _ => return None,
    };
    let size = f64::from_bits(bits).abs().to_bits();
    let fraction = size & ((1 << FRACTION_BITS) - 1);
    let (Ok(stored), Ok(place)) = (
        i16::try_from(size >> FRACTION_BITS),
        i16::try_from(fraction.trailing_zeros()),
    ) else {
        return None;
    };
    match (stored, fraction) {
        (0, _) if fraction.is_power_of_two() => LEAST_EXPONENT.checked_add(place),
        (1.., 0) if f64::from_bits(size).is_finite() => stored.checked_sub(EXPONENT_BIAS),
        _ => None,
    }
}

/// The bits, as a 64-bit number, of the number of this width nearest to `text`.
fn nearest(text: &str, width: FloatWidth) -> Option<u64> {
    let number = match width {
        FloatWidth::Single => text.parse::<f32>().map(f64::from),
        FloatWidth::Double => text.parse::<f64>(),
    };
    let Ok(number) = number else {
        return None;
    };
    Some(number.to_bits())
}

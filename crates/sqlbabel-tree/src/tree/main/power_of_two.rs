//! `power_of_two`: the exponent of a divisor that is a power of two.

use crate::operations::models::{FloatSource, FloatWidth, Operation, ToFloatRule};
use crate::tree::models::{Node, Value};

/// The bits of a 64-bit floating-point number after its exponent.
const FRACTION_BITS: u32 = 52;
/// What is taken off a stored exponent.
const EXPONENT_BIAS: i16 = 1023;
/// The exponent of the smallest number above zero.
const LEAST_EXPONENT: i16 = -1074;

/// The exponent, when `node` is a number written in the query that is 2 to a whole power once its sign is dropped and it is rounded to 64 bits. It is told from the number's bits. `None` for every other node, and for a number rounded in any way but to the nearest.
#[must_use]
pub fn power_of_two(node: &Node) -> Option<i16> {
    let bits = match node {
        Node::Value(Value::Double(number)) => number.bits,
        Node::Operation {
            operation:
                Operation::ToFloat {
                    value: FloatSource::Exact(_),
                    width: FloatWidth::Double,
                    rule: ToFloatRule::Nearest,
                },
            operands,
        } => match operands.as_slice() {
            [Node::Value(Value::Integer(number))] => nearest(&number.to_string())?,
            [Node::Value(Value::Decimal(number))] => {
                nearest(&format!("{}e-{}", number.unscaled, number.scale))?
            }
            _ => return None,
        },
        _ => return None,
    };
    let size = f64::from_bits(bits).abs().to_bits();
    let fraction = size & ((1 << FRACTION_BITS) - 1);
    let stored = i16::try_from(size >> FRACTION_BITS).ok()?;
    match (stored, fraction) {
        (0, _) if fraction.is_power_of_two() => {
            LEAST_EXPONENT.checked_add(i16::try_from(fraction.trailing_zeros()).ok()?)
        }
        (1.., 0) if f64::from_bits(size).is_finite() => stored.checked_sub(EXPONENT_BIAS),
        _ => None,
    }
}

/// The bits of the 64-bit number nearest to `text`.
fn nearest(text: &str) -> Option<u64> {
    text.parse::<f64>().ok().map(f64::to_bits)
}

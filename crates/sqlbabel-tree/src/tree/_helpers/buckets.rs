//! The node for a bucket number, and its bounds as exact numbers.

use crate::operations::models::{BucketOf, DecimalType, NumberType, Operation, WholeType};
use crate::tree::models::{DecimalConstant, Node, Unread, Value};

/// `value` beside `bounds`, which must be at least one.
pub(crate) fn bucket(
    value: Node,
    of: BucketOf,
    bounds: Vec<Value>,
    result: WholeType,
) -> Result<Node, Unread> {
    let count = u16::try_from(bounds.len()).map_err(|_| Unread::Unsupported)?;
    if count == 0 {
        return Err(Unread::Unsupported);
    }
    let mut operands = vec![value];
    operands.extend(bounds.into_iter().map(Node::Value));
    Ok(Node::Operation {
        operation: Operation::Bucket {
            of,
            bounds: count,
            result,
        },
        operands,
    })
}

/// `None` for a bound that is not an exact number.
pub(crate) fn as_decimal(bound: &Value) -> Option<DecimalConstant> {
    match bound {
        Value::Integer(number) => Some(DecimalConstant {
            unscaled: i128::from(*number),
            scale: 0,
        }),
        Value::Decimal(number) => Some(*number),
        _ => None,
    }
}

/// The smallest type that holds `bound`.
pub(crate) fn type_of(bound: &DecimalConstant) -> Option<NumberType> {
    let digits = bound.unscaled.unsigned_abs().to_string().len();
    let Ok(digits) = u8::try_from(digits) else {
        return None;
    };
    let precision = digits.max(bound.scale);
    Some(NumberType::Decimal(DecimalType {
        precision,
        scale: bound.scale,
    }))
}

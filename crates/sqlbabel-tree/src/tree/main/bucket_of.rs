//! `bucket_of`: a number beside a written list of bounds.

use crate::operations::main::exact::exact_extreme::exact_extreme;
use crate::operations::models::{
    BucketNan, BucketOf, DecimalType, NumberType, Operation, WholeType,
};
use crate::tree::models::{DecimalConstant, Node, Unread, Value};

/// How many of these exact `bounds` the exact `number` has reached. They must be whole numbers or decimals, and at least one, lowest first.
pub fn bucket_of_exact(
    (value, number): (Node, NumberType),
    bounds: Vec<Value>,
    result: WholeType,
) -> Result<Node, Unread> {
    let decimals = bounds
        .iter()
        .map(as_decimal)
        .collect::<Option<Vec<DecimalConstant>>>()
        .ok_or(Unread::Unsupported)?;
    let kinds: Vec<NumberType> = decimals.iter().filter_map(type_of).collect();
    let every = exact_extreme(&kinds).ok_or(Unread::Unsupported)?;
    let steps = decimals
        .iter()
        .map(|bound| {
            let zeros = every.scale.checked_sub(bound.scale)?;
            bound
                .unscaled
                .checked_mul(10_i128.checked_pow(zeros.into())?)
        })
        .collect::<Option<Vec<i128>>>()
        .ok_or(Unread::Unsupported)?;
    let of = BucketOf::Exact {
        number,
        bounds: every,
    };
    if steps.is_sorted() && kinds.len() == bounds.len() {
        bucket(value, of, bounds, result)
    } else {
        Err(Unread::Unsupported)
    }
}

/// The same in 64-bit floating point.
pub fn bucket_of_float(
    value: Node,
    nan: BucketNan,
    bounds: Vec<Value>,
    result: WholeType,
) -> Result<Node, Unread> {
    let numbers = bounds
        .iter()
        .map(|bound| match bound {
            Value::Double(number) => Some(f64::from_bits(number.bits)),
            _ => None,
        })
        .collect::<Option<Vec<f64>>>()
        .ok_or(Unread::Unsupported)?;
    if numbers.is_sorted() {
        bucket(value, BucketOf::Double(nan), bounds, result)
    } else {
        Err(Unread::Unsupported)
    }
}

fn bucket(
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

fn as_decimal(bound: &Value) -> Option<DecimalConstant> {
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
fn type_of(bound: &DecimalConstant) -> Option<NumberType> {
    let digits = bound.unscaled.unsigned_abs().to_string().len();
    let precision = u8::try_from(digits).ok()?.max(bound.scale);
    Some(NumberType::Decimal(DecimalType {
        precision,
        scale: bound.scale,
    }))
}

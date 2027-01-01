//! `bucket_of_float`: a floating-point number beside a written list of bounds.

use crate::operations::models::{BucketNan, BucketOf, WholeType};
use crate::tree::_helpers::buckets::bucket;
use crate::tree::models::{Node, Unread, Value};

/// How many of these `bounds` a 64-bit floating-point number has reached. They must be floating-point numbers, and at least one, lowest first.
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

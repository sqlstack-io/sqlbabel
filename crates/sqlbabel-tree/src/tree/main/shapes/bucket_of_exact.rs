//! `bucket_of_exact`: an exact number beside a written list of bounds.

use crate::operations::main::exact::exact_extreme::exact_extreme;
use crate::operations::models::{BucketOf, NumberType, WholeType};
use crate::tree::_helpers::buckets::{as_decimal, bucket, type_of};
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

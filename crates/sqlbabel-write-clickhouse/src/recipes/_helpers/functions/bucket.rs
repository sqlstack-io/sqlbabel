//! `bucket`: ClickHouse's SQL for how many of some bounds a number has reached.

use sqlbabel_tree::operations::main::exact::exact_extreme::exact_extreme;
use sqlbabel_tree::operations::main::sql::bucket_sql::bucket_sql;
use sqlbabel_tree::operations::models::{BucketNan, BucketOf, NumberType, Operation};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::accurate_cast;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 76;
/// The most digits when one side is a whole number.
const MOST_BESIDE_WHOLE: u8 = 38;
/// The text before and after a number in the check for NaN.
const IS_NAN: (&str, &str) = ("isNaN(", ")");

/// ClickHouse compares a whole number with a decimal of up to 38 digits, and two decimals of up to 76.
pub(crate) fn bucket(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::Bucket { of, bounds, result } = operation else {
        return None;
    };
    let is_nan = match of {
        BucketOf::Exact {
            number,
            bounds: every,
        } => {
            let most = match number {
                NumberType::Whole(_) => MOST_BESIDE_WHOLE,
                NumberType::Decimal(_) => MAX_PRECISION,
            };
            let every = exact_extreme(&[number, NumberType::Decimal(every)])?;
            if every.precision > most {
                return None;
            }
            None
        }
        BucketOf::Double(BucketNan::Null) => Some(IS_NAN),
        BucketOf::Double(BucketNan::Last) => None,
    };
    let pieces = bucket_sql(bounds, is_nan);
    accurate_cast(pieces, result)
}

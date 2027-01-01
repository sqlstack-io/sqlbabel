//! `bucket`: Databricks's SQL for how many of some bounds a number has reached.

use sqlbabel_tree::operations::main::exact::exact_extreme::exact_extreme;
use sqlbabel_tree::operations::main::sql::bucket_sql::bucket_sql;
use sqlbabel_tree::operations::models::{BucketNan, BucketOf, NumberType, Operation, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// The most digits a decimal holds.
const MAX_PRECISION: u8 = 38;
/// The type of a whole number written in a query.
const OWN: WholeType = WholeType {
    bits: 32,
    signed: true,
};
/// The text before and after a number in the check for NaN.
const IS_NAN: (&str, &str) = ("ISNAN(", ")");

/// Databricks rounds one side when both together need more than 38 digits, which could give another bucket, so those are not written.
pub(crate) fn bucket(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::Bucket { of, bounds, result } = operation else {
        return None;
    };
    let is_nan = match of {
        BucketOf::Exact {
            number,
            bounds: every,
        } => {
            let every = exact_extreme(&[number, NumberType::Decimal(every)])?;
            if every.precision > MAX_PRECISION {
                return None;
            }
            None
        }
        BucketOf::Double(BucketNan::Null) => Some(IS_NAN),
        BucketOf::Double(BucketNan::Last) => None,
    };
    let pieces = bucket_sql(bounds, is_nan);
    if result == OWN {
        return Some(pieces);
    }
    cast(pieces, column_type(result)?)
}

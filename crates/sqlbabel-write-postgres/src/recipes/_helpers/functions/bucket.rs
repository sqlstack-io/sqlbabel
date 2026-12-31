//! `bucket`: PostgreSQL's SQL for how many of some bounds a number has reached.

use sqlbabel_tree::operations::main::sql::bucket_function::bucket_function;
use sqlbabel_tree::operations::main::sql::bucket_sql::bucket_sql;
use sqlbabel_tree::operations::models::{BucketNan, BucketOf, Operation, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::numbers::whole::cast;
use crate::recipes::main::column_type::column_type;

/// The type of a whole number written in a query.
const OWN: WholeType = WholeType {
    bits: 32,
    signed: true,
};
/// The text before and after a number in the check for NaN.
const IS_NAN: (&str, &str) = ("", " = 'NaN'");

/// `width_bucket` compares exact numbers, and NaN is its greatest number.
pub(crate) fn bucket(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::Bucket { of, bounds, result } = operation else {
        return None;
    };
    let pieces = match of {
        BucketOf::Double(BucketNan::Null) => bucket_sql(bounds, Some(IS_NAN)),
        BucketOf::Exact { .. } | BucketOf::Double(BucketNan::Last) => {
            bucket_function(["width_bucket(", ", ARRAY[", "])"], bounds)
        }
    };
    if result == OWN {
        return Some(pieces);
    }
    cast(pieces, column_type(result)?)
}

//! `bucket`: BigQuery's SQL for how many of some bounds a number has reached.

use sqlbabel_tree::operations::main::exact::exact_extreme::exact_extreme;
use sqlbabel_tree::operations::main::sql::bucket_function::bucket_function;
use sqlbabel_tree::operations::main::sql::bucket_sql::bucket_sql;
use sqlbabel_tree::operations::models::{BucketNan, BucketOf, NumberType, Operation, WholeType};
use sqlbabel_tree::writing::models::Piece;

use crate::recipes::_helpers::operators::exact_divide::fits_bignumeric;
use crate::recipes::main::column_type::column_type;

/// The type of a whole number written in a query.
const OWN: WholeType = WholeType {
    bits: 64,
    signed: true,
};

/// BigQuery's own function takes a whole number beside whole numbers, and floating point, where NaN gives NULL. It takes a decimal only beside bounds of the same type, so that is written out, in a BIGNUMERIC at most.
pub(crate) fn bucket(operation: Operation) -> Option<Vec<Piece>> {
    let Operation::Bucket { of, bounds, result } = operation else {
        return None;
    };
    let is_own = match of {
        BucketOf::Exact {
            number,
            bounds: every,
        } => {
            if !fits_bignumeric(exact_extreme(&[number, NumberType::Decimal(every)])?) {
                return None;
            }
            let is_whole = |whole| column_type(whole) == Some(NumberType::Whole(OWN));
            every.scale == 0 && matches!(number, NumberType::Whole(whole) if is_whole(whole))
        }
        BucketOf::Double(nan) => nan == BucketNan::Null,
    };
    let pieces = if is_own {
        bucket_function(["RANGE_BUCKET(", ", [", "])"], bounds)
    } else {
        bucket_sql(bounds, None)
    };
    (result.bits <= OWN.bits).then_some(pieces)
}
